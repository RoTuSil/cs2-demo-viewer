package main

import (
	"encoding/json"
	"io"
	"strconv"

	"github.com/golang/snappy"
	dem "github.com/markus-wa/demoinfocs-golang/v5/pkg/demoinfocs"
	"google.golang.org/protobuf/encoding/protowire"
)

// rank is what a player was worth to Valve's matchmaking. Kind: 6 and 12 competitive, 7 wingman, 11 premier.
type rank struct {
	Kind int `json:"kind"`
	Rank int `json:"rank"`
	Wins int `json:"wins"`
	// What the match made of it. Missing where the recording ends before that.
	After *int `json:"after,omitempty"`
}

// ranks reads who had which rank, and nothing else: the beginning says what everybody came with, and shortly before the end stands what the match changed.
func ranks(f io.ReadSeeker, out io.Writer) error {
	all := map[string]*rank{}
	atStart(struct{ io.Reader }{f}, all) // the parser would close a file
	if _, err := f.Seek(0, io.SeekStart); err == nil {
		atEnd(f, all)
	}
	return json.NewEncoder(out).Encode(all)
}

func atStart(f io.Reader, all map[string]*rank) {
	defer func() { _ = recover() }() // a damaged demo: what was found until then will do
	p := dem.NewParser(f)
	defer p.Close()
	for n, same := 0, 0; n < 64*90 && same < 10; n++ {
		if more, err := p.ParseNextFrame(); err != nil || !more {
			return
		}
		if n%32 != 0 {
			continue
		}
		l := p.GameState().Participants().Playing()
		full := len(l) > 1
		for _, x := range l {
			if x == nil || x.SteamID64 == 0 || x.Entity == nil {
				continue
			}
			if x.RankType() <= 0 {
				full = false
				continue
			}
			id := strconv.FormatUint(x.SteamID64, 10)
			if all[id] == nil {
				all[id] = &rank{Kind: x.RankType(), Rank: x.Rank(), Wins: x.CompetitiveWins()}
				same = 0
			}
		}
		if full {
			same++
		}
	}
}

const (
	packet     = 7        // DEM_Packet
	compressed = 64       // DEM_IsCompressed
	rankUpdate = 352      // CS_UM_ServerRankUpdate
	tail       = 16 << 20 // several minutes; the message comes about 20 seconds before the end
)

type frame struct {
	cmd  uint64
	data []byte
}

// atEnd looks through the last part of the recording for the message that tells everybody's new rank.
func atEnd(f io.ReadSeeker, all map[string]*rank) {
	head := make([]byte, 7)
	if _, err := io.ReadFull(f, head); err != nil || string(head) != "PBDEMS2" {
		return
	}
	size, err := f.Seek(0, io.SeekEnd)
	if err != nil {
		return
	}
	if _, err = f.Seek(max(16, size-tail), io.SeekStart); err != nil {
		return
	}
	b, err := io.ReadAll(f)
	if err != nil {
		return
	}
	// Where a frame begins is not marked: it is where one frame follows the other up to the very end.
	var l []frame
	for i := 0; i < len(b) && l == nil; i++ {
		l = frames(b[i:])
	}
	for i := len(l) - 1; i >= 0; i-- {
		if l[i].cmd&^compressed != packet {
			continue
		}
		b := l[i].data
		if l[i].cmd&compressed != 0 {
			if b, err = snappy.Decode(nil, b); err != nil {
				continue
			}
		}
		if m := message(field(b, 3), rankUpdate); m != nil {
			update(m, all)
			return
		}
	}
}

// frames takes a recording apart. Nil if it does not come out even.
func frames(b []byte) (l []frame) {
	for was := uint64(0); len(b) > 0; {
		var v [3]uint64 // what it is, the tick, how long it is
		for i := range v {
			x, k := protowire.ConsumeVarint(b)
			if k < 0 {
				return nil
			}
			v[i], b = x, b[k:]
		}
		if v[0]&^compressed > 20 || v[1] < was && v[1] != 0 || v[2] > uint64(len(b)) {
			return nil
		}
		was = v[1]
		l = append(l, frame{v[0], b[:v[2]]})
		b = b[v[2]:]
	}
	return l
}

func update(m []byte, all map[string]*rank) {
	each(m, func(n protowire.Number, v uint64, b []byte) {
		if n != 1 || b == nil {
			return
		}
		var got [7]uint64
		each(b, func(n protowire.Number, v uint64, _ []byte) {
			if n < 7 {
				got[n] = v
			}
		})
		id := strconv.FormatUint(76561197960265728+uint64(uint32(got[1])), 10)
		if all[id] == nil { // gone before the beginning was read, or came later
			all[id] = &rank{Kind: int(got[6]), Rank: int(got[2]), Wins: int(got[4])}
		}
		after := int(got[3])
		all[id].After = &after
	})
}

// each calls back for every field of a message: numbers in v, everything with a length in b.
func each(m []byte, do func(n protowire.Number, v uint64, b []byte)) {
	for len(m) > 0 {
		n, t, k := protowire.ConsumeTag(m)
		if k < 0 {
			return
		}
		m = m[k:]
		switch t {
		case protowire.VarintType:
			v, k := protowire.ConsumeVarint(m)
			if k < 0 {
				return
			}
			do(n, v, nil)
			m = m[k:]
		case protowire.BytesType:
			b, k := protowire.ConsumeBytes(m)
			if k < 0 {
				return
			}
			do(n, 0, b)
			m = m[k:]
		default:
			k := protowire.ConsumeFieldValue(n, t, m)
			if k < 0 {
				return
			}
			m = m[k:]
		}
	}
}

func field(m []byte, want protowire.Number) (got []byte) {
	each(m, func(n protowire.Number, _ uint64, b []byte) {
		if n == want && b != nil {
			got = b
		}
	})
	return got
}

// message finds the first message of a kind in the data of a packet, where nothing begins at a whole byte.
func message(b []byte, want uint32) []byte {
	at, end := 0, len(b)*8
	bits := func(n int) (v uint32) {
		for i := 0; i < n && at < end; i++ {
			v |= uint32(b[at>>3]>>(at&7)&1) << i
			at++
		}
		return v
	}
	for end-at > 16 {
		kind := bits(6)
		if more := kind >> 4; more > 0 {
			kind = kind&15 | bits([]int{0, 4, 8, 28}[more])<<4
		}
		size := 0
		for shift := 0; shift < 35; shift += 7 {
			x := bits(8)
			size |= int(x&127) << shift
			if x < 128 {
				break
			}
		}
		if size > (end-at)/8 {
			return nil
		}
		if kind != want {
			at += size * 8
			continue
		}
		m := make([]byte, size)
		for i := range m {
			m[i] = byte(bits(8))
		}
		return m
	}
	return nil
}
