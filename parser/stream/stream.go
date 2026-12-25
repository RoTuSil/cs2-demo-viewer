// Package stream writes the playback stream both parsers share.
//
// The stream is a sequence of messages: u32 type, u32 length, payload (little endian).
//
//	1 = JSON array of events
//	2 = frame chunk: u32 frames, u32 slots, i32 ticks[frames], then frames*slots records
//	3 = JSON summary, always the last message
package stream

import (
	"bufio"
	"encoding/binary"
	"encoding/json"
	"io"
	"math"
)

const (
	MsgEvents = 1
	MsgFrames = 2
	MsgEnd    = 3

	RecordSize  = 28
	ChunkFrames = 512
)

// Flags in Sample.Flags.
const (
	FlagPresent = 1 << iota
	FlagAlive
	FlagDucking
	FlagAirborne
	FlagScoped
	FlagWalking
	FlagDefusing
	FlagHelmet
)

// Flags in Sample.Extra. The two lowest bits hold the team (2 = T, 3 = CT).
const (
	ExtraBomb = 1 << (iota + 2)
	ExtraKit
	ExtraPlanting
	ExtraReloading
	ExtraBot
	ExtraLadder
)

// Sample is the state of one player at one tick.
type Sample struct {
	X, Y, Z    float32
	Yaw, Pitch float32 // degrees
	HP, Armor  uint8
	Weapon     uint8 // index into the weapon table
	Flags      uint8
	Extra      uint8
	Flash      uint8 // remaining blindness, 1/25 s
	Ammo       uint8
	Reserve    uint8
	Money      uint16
	Duck       uint8 // 0 = standing, 255 = fully crouched
}

type Writer struct {
	w      *bufio.Writer
	ticks  []int32
	rows   [][]Sample
	slots  int
	events []map[string]any
	Frames int
	err    error
}

func NewWriter(w io.Writer) *Writer {
	return &Writer{w: bufio.NewWriterSize(w, 1<<20)}
}

func (s *Writer) Event(kind string, tick int, fields map[string]any) {
	if fields == nil {
		fields = map[string]any{}
	}
	fields["t"] = kind
	fields["k"] = tick
	s.events = append(s.events, fields)
}

func (s *Writer) Frame(tick int, row []Sample) error {
	s.ticks = append(s.ticks, int32(tick))
	s.rows = append(s.rows, append([]Sample(nil), row...))
	if len(row) > s.slots {
		s.slots = len(row)
	}
	s.Frames++
	if len(s.ticks) >= ChunkFrames {
		return s.Flush()
	}
	return s.err
}

func (s *Writer) message(kind uint32, payload []byte) {
	if s.err != nil {
		return
	}
	var h [8]byte
	binary.LittleEndian.PutUint32(h[0:], kind)
	binary.LittleEndian.PutUint32(h[4:], uint32(len(payload)))
	if _, s.err = s.w.Write(h[:]); s.err == nil {
		_, s.err = s.w.Write(payload)
	}
}

// Flush sends what is buffered. Events go first so a frame never refers to an unknown weapon or player.
func (s *Writer) Flush() error {
	if len(s.events) > 0 {
		b, err := json.Marshal(s.events)
		if err != nil {
			return err
		}
		s.message(MsgEvents, b)
		s.events = s.events[:0]
	}
	if n := len(s.ticks); n > 0 {
		b := make([]byte, 8+4*n+n*s.slots*RecordSize)
		binary.LittleEndian.PutUint32(b[0:], uint32(n))
		binary.LittleEndian.PutUint32(b[4:], uint32(s.slots))
		for i, t := range s.ticks {
			binary.LittleEndian.PutUint32(b[8+4*i:], uint32(t))
		}
		for i, row := range s.rows {
			for j := range row {
				put(b[8+4*n+(i*s.slots+j)*RecordSize:], &row[j])
			}
		}
		s.message(MsgFrames, b)
		s.ticks, s.rows, s.slots = s.ticks[:0], s.rows[:0], 0
	}
	if s.err == nil {
		s.err = s.w.Flush()
	}
	return s.err
}

func (s *Writer) End(summary map[string]any) error {
	if err := s.Flush(); err != nil {
		return err
	}
	summary["frames"] = s.Frames
	b, err := json.Marshal(summary)
	if err != nil {
		return err
	}
	s.message(MsgEnd, b)
	if s.err == nil {
		s.err = s.w.Flush()
	}
	return s.err
}

func put(b []byte, p *Sample) {
	le := binary.LittleEndian
	le.PutUint32(b[0:], math.Float32bits(p.X))
	le.PutUint32(b[4:], math.Float32bits(p.Y))
	le.PutUint32(b[8:], math.Float32bits(p.Z))
	le.PutUint16(b[12:], angle(p.Yaw))
	le.PutUint16(b[14:], angle(p.Pitch))
	b[16], b[17], b[18], b[19] = p.HP, p.Armor, p.Weapon, p.Flags
	b[20], b[21], b[22], b[23] = p.Extra, p.Flash, p.Ammo, p.Reserve
	le.PutUint16(b[24:], p.Money)
	b[26] = p.Duck
}

// angle packs degrees into a full-turn 16 bit integer.
func angle(deg float32) uint16 {
	turns := math.Mod(float64(deg)/360, 1)
	if turns < 0 {
		turns++
	}
	return uint16(int(math.Round(turns*65536)) & 0xffff)
}
