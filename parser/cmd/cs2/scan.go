package main

import (
	"encoding/json"
	"io"
	"math"
	"sort"
	"strconv"

	dem "github.com/markus-wa/demoinfocs-golang/v5/pkg/demoinfocs"
	"github.com/markus-wa/demoinfocs-golang/v5/pkg/demoinfocs/common"
	"github.com/markus-wa/demoinfocs-golang/v5/pkg/demoinfocs/events"

	"demoweb/parser/stream"
)

// A scan reads a whole demo once and keeps only what is worth finding again: every kill with the ways it was
// special, and the feats that take longer than one kill.

type scanKill struct {
	K    int      `json:"k"`           // tick
	A    string   `json:"a"`           // Steam number of the killer
	V    string   `json:"v"`           // and of the victim
	W    int      `json:"w"`           // equipment number
	R    int      `json:"r"`           // round
	D    int      `json:"d,omitempty"` // metres
	Tags []string `json:"t,omitempty"`
	Z    string   `json:"z,omitempty"` // the game's name of the place the killer stood in
	Y    string   `json:"y,omitempty"` // and of the victim's
	P    [3]int   `json:"p"`           // where that was, in the game\'s units
	O    [3]int   `json:"o"`           // and the victim
	C    *came    `json:"c,omitempty"` // how it came about, if that was asked for

	swing float64
}

// came is what both did in the seconds before a kill, a sample for every tick. Whoever knows the walls can tell from it
// when the victim came into view.
type came struct {
	F int            `json:"f"` // tick of the first sample
	A [][6]float32   `json:"a"` // the killer: place, height of the eyes, yaw and pitch
	V [][4]float32   `json:"v"` // the victim: place, height of the eyes
	S []int          `json:"s"` // ticks of the killer's shots
	O [][][4]float32 `json:"o"` // everybody else they could have fired at, at each of those
}

// owed is a kill of which it has still to be told how it came about: the shot is sometimes reported after what it did.
type owed struct {
	i, t int
	a, v *mover
}

type sample struct {
	t int
	p [6]float32
}

type shot struct {
	t    int
	foes [][4]float32
}

const before = 3.0 // seconds that are kept

type scanFeat struct {
	T  string   `json:"t"`            // ace, multi, clutch, bhop, ninja
	P  string   `json:"p"`            // Steam number
	K  int      `json:"k"`            // first tick
	E  int      `json:"e"`            // last tick
	N  int      `json:"n"`            // kills, enemies left or hops
	R  int      `json:"r"`            // round
	S  int      `json:"s,omitempty"`  // top speed of a run of hops
	I  []int    `json:"i,omitempty"`  // kills that belong to it
	Z  []string `json:"z,omitempty"`  // places, for feats without kills
	At [][3]int `json:"at,omitempty"` // and points along them
}

type scanPlayer struct {
	ID    string `json:"id"`
	Name  string `json:"name"`
	Kills int    `json:"kills"`
	Died  int    `json:"died"`
}

type mover struct {
	x, y, z, vz    float64
	speed          float64
	tick           int
	fell           int // tick of the last fast fall
	air            int // tick the player left the ground, 0 on it
	views          [64][3]float64
	scoped         int
	fired, before  int // last two shots
	hits           map[uint64]int
	hop, hops      int // tick of the last hop, hops in a row
	from           int
	top            float64
	places         []string // where a run of hops led through
	way            [][3]int
	kills          []int
	alive, present bool
	track          []sample
	shots          []shot
	team           common.Team
}

type scanner struct {
	p       dem.Parser
	rate    float64
	mapName string
	moves   map[uint64]*mover
	names   map[uint64]string
	kills   []scanKill
	feats   []scanFeat
	round   int
	start   int
	last    map[common.Team]*lastMan
	scanned int
	sight   bool // whether to tell how kills came about
	open    []owed
	lastT   int
}

type lastMan struct {
	id     uint64
	n, k   int
	first  int
	wonBy  common.Team
	isOver bool
}

func id64(p *common.Player) uint64 {
	if p.SteamID64 == 0 {
		return 1<<63 | uint64(p.UserID)
	}
	return p.SteamID64
}

func (s *scanner) mover(p *common.Player) *mover {
	id := id64(p)
	m := s.moves[id]
	if m == nil {
		m = &mover{hits: map[uint64]int{}}
		s.moves[id] = m
	}
	if p.Name != "" {
		s.names[id] = p.Name
	}
	return m
}

// placeOf is the game's own name of the part of the map a player is in, such as BombsiteA. Not every demo has it.
func placeOf(p *common.Player) (name string) {
	defer func() { _ = recover() }()
	return p.LastPlaceName()
}

func whole(x, y, z float64) [3]int {
	return [3]int{int(math.Round(x)), int(math.Round(y)), int(math.Round(z))}
}

func (m *mover) spot() [3]int { return whole(m.x, m.y, m.z) }

func (m *mover) passes(place string) {
	if place == "" {
		return
	}
	for _, o := range m.places {
		if o == place {
			return
		}
	}
	m.places = append(m.places, place)
}

func num(id uint64) string { return strconv.FormatUint(id, 10) }

func (s *scanner) ticks(seconds float64) int { return int(seconds * s.rate) }

func (s *scanner) handlers() {
	p := s.p
	tick := func() int { return p.GameState().IngameTick() }
	warm := func() bool { return p.GameState().IsWarmupPeriod() }

	p.RegisterEventHandler(func(events.FrameDone) { s.frame(tick()) })
	p.RegisterEventHandler(func(events.RoundStart) {
		s.close()
		s.round, s.start = p.GameState().TotalRoundsPlayed()+1, tick()
	})
	p.RegisterEventHandler(func(e events.WeaponFire) {
		if e.Shooter == nil || e.Weapon == nil {
			return
		}
		if m, t := s.mover(e.Shooter), tick(); t != m.fired {
			m.before, m.fired = m.fired, t
			if s.sight {
				m.shots = append(m.shots, shot{t, s.foes(e.Shooter)})
			}
		}
	})
	p.RegisterEventHandler(func(e events.PlayerHurt) {
		if e.Player != nil && e.Attacker != nil && e.Attacker != e.Player {
			s.mover(e.Player).hits[id64(e.Attacker)]++
		}
	})
	p.RegisterEventHandler(func(e events.Kill) {
		if !warm() {
			s.kill(e, tick())
		}
	})
	p.RegisterEventHandler(func(e events.BombDefused) {
		if e.Player == nil || warm() {
			return
		}
		n := 0
		for _, o := range p.GameState().TeamTerrorists().Members() {
			if o.IsAlive() {
				n++
			}
		}
		if n > 0 {
			t := tick()
			s.feats = append(s.feats, scanFeat{T: "ninja", P: num(id64(e.Player)), K: t - s.ticks(6), E: t, N: n, R: s.round, Z: some(placeOf(e.Player)), At: [][3]int{s.mover(e.Player).spot()}})
		}
	})
	p.RegisterEventHandler(func(e events.RoundEnd) {
		if warm() {
			return
		}
		if l := s.last[e.Winner]; l != nil && l.n >= 2 {
			var in []int
			for i := len(s.kills) - 1; i >= 0 && s.kills[i].K >= l.k; i-- {
				if s.kills[i].A == num(l.id) {
					in = append([]int{i}, in...)
				}
			}
			s.feats = append(s.feats, scanFeat{T: "clutch", P: num(l.id), K: l.k, E: tick(), N: l.n, R: s.round, I: in})
		}
		s.last = map[common.Team]*lastMan{}
	})
}

func tenth(v float64) float32 { return float32(math.Round(v*10) / 10) }

func eyes(p *common.Player) float32 {
	return tenth(64 - 18*float64(duckAmount(p, p.IsDucking()))/255)
}

func (s *scanner) foes(me *common.Player) (l [][4]float32) {
	for _, o := range s.p.GameState().Participants().Playing() {
		if o.Team != me.Team && o.IsAlive() {
			q := o.Position()
			l = append(l, [4]float32{tenth(q.X), tenth(q.Y), tenth(q.Z), eyes(o)})
		}
	}
	return l
}

// came puts together what is known of the time before a kill.
func (s *scanner) came(a, v *mover, t int) *came {
	if len(a.track) == 0 || len(v.track) == 0 {
		return nil
	}
	c := &came{F: t - s.ticks(before)}
	i, j := 0, 0
	for k := c.F; k <= t; k++ {
		for i+1 < len(a.track) && a.track[i+1].t <= k {
			i++
		}
		for j+1 < len(v.track) && v.track[j+1].t <= k {
			j++
		}
		p := v.track[j].p
		c.A, c.V = append(c.A, a.track[i].p), append(c.V, [4]float32{p[0], p[1], p[2], p[3]})
	}
	for _, x := range a.shots {
		if x.t >= c.F && x.t <= t+1 {
			l := make([][4]float32, 0, len(x.foes))
			for _, o := range x.foes {
				// The victim is among them.
				if n := x.t - c.F; n < len(c.V) && math.Hypot(float64(o[0]-c.V[n][0]), float64(o[1]-c.V[n][1])) < 40 && math.Abs(float64(o[2]-c.V[n][2])) < 40 {
					continue
				}
				l = append(l, o)
			}
			c.S, c.O = append(c.S, x.t), append(c.O, l)
		}
	}
	return c
}

// settle tells how the kills up to a tick came about.
func (s *scanner) settle(until int) {
	for len(s.open) > 0 && s.open[0].t <= until {
		o := s.open[0]
		s.kills[o.i].C = s.came(o.a, o.v, o.t)
		s.open = s.open[1:]
	}
}

// close ends a round: kills of one player that make a multi-kill are put together.
func (s *scanner) close() {
	for id, m := range s.moves {
		if n := len(m.kills); n >= 3 {
			kind := "multi"
			if n >= 5 {
				kind = "ace"
			}
			s.feats = append(s.feats, scanFeat{T: kind, P: num(id), K: s.kills[m.kills[0]].K, E: s.kills[m.kills[n-1]].K, N: n, R: s.kills[m.kills[0]].R, I: m.kills})
		}
		m.kills, m.hits = nil, map[uint64]int{}
	}
	s.last = map[common.Team]*lastMan{}
}

// swing is the angle the aim has turned since a tick, in degrees. Demos can skip ticks, so a near one will do.
func (m *mover) swing(since int, yaw, pitch float64) float64 {
	for d := 0; d < 6; d++ {
		if o := m.views[((since-d)%64+64)%64]; o[2] == float64(since-d) {
			return math.Hypot(angle(yaw, o[0])*math.Cos(pitch*math.Pi/180), angle(pitch, o[1]))
		}
	}
	return 0
}

func angle(a, b float64) float64 { return math.Abs(math.Mod(a-b+540, 360) - 180) }

func (s *scanner) kill(e events.Kill, t int) {
	if e.Victim == nil {
		return
	}
	v := s.mover(e.Victim)
	defer func() { v.hits = map[uint64]int{} }()
	if e.Killer == nil || e.Killer == e.Victim || e.Killer.Team == e.Victim.Team || e.Weapon == nil {
		s.lastMen(t)
		return
	}
	a, id, class, w := s.mover(e.Killer), id64(e.Killer), e.Weapon.Class(), e.Weapon.Type
	k := scanKill{K: t, A: num(id), V: num(id64(e.Victim)), W: int(w), R: s.round, Z: placeOf(e.Killer), Y: placeOf(e.Victim), P: a.spot(), O: v.spot()}
	d := math.Sqrt((a.x-v.x)*(a.x-v.x)+(a.y-v.y)*(a.y-v.y)+(a.z-v.z)*(a.z-v.z)) * 0.0254
	k.D = int(math.Round(d))
	tag := func(on bool, name string) {
		if on {
			k.Tags = append(k.Tags, name)
		}
	}
	gun := class == common.EqClassPistols || class == common.EqClassSMG || class == common.EqClassHeavy || class == common.EqClassRifle
	sniper := w == common.EqAWP || w == common.EqSSG08 || w == common.EqScar20 || w == common.EqG3SG1
	bolt := w == common.EqAWP || w == common.EqSSG08
	if s.sight && gun {
		s.open = append(s.open, owed{len(s.kills), t, a, v})
	}
	tag(e.IsHeadshot, "hs")
	// One tap: a single bullet to the head, not out of a spray, and nothing else needed.
	tag(gun && !sniper && class != common.EqClassHeavy && e.IsHeadshot && v.hits[id] <= 1 && (a.before == 0 || a.fired-a.before >= s.ticks(0.45)), "onetap")
	tag(gun && e.PenetratedObjects > 0, "wall")
	tag(gun && e.ThroughSmoke, "smoke")
	tag(sniper && e.NoScope, "noscope")
	tag(e.AttackerBlind, "blind")
	tag(gun && a.air > 0 && t-a.air >= s.ticks(0.12), "jump")
	tag(gun && v.air > 0 && t-v.air >= s.ticks(0.2), "airshot")
	tag(bolt && !e.NoScope && a.scoped > 0 && t-a.scoped <= s.ticks(0.4), "quick")
	tag(gun && d >= 45, "far")
	tag(w == common.EqKnife, "knife")
	tag(w == common.EqZeus, "zeus")
	tag(w == common.EqHE, "he")
	if gun {
		// How far the aim swung in the third of a second before the shot.
		k.swing = a.swing(t-s.ticks(0.32), float64(e.Killer.ViewDirectionX()), float64(e.Killer.ViewDirectionY()))
		tag(k.swing >= 25, "flick")
	}
	if n := len(s.kills); gun && n > 0 && s.kills[n-1].K == t && s.kills[n-1].A == k.A && s.kills[n-1].W == k.W && a.fired != a.before {
		k.Tags = append(k.Tags, "collateral")
		if o := s.kills[n-1].Tags; len(o) == 0 || o[len(o)-1] != "collateral" {
			s.kills[n-1].Tags = append(o, "collateral")
		}
	}
	a.kills = append(a.kills, len(s.kills))
	s.kills = append(s.kills, k)
	s.lastMen(t)
}

func some(place string) []string {
	if place == "" {
		return nil
	}
	return []string{place}
}

// lastMen notices when somebody is left alone against several.
func (s *scanner) lastMen(t int) {
	left := map[common.Team][]uint64{}
	for _, p := range s.p.GameState().Participants().Playing() {
		if p.IsAlive() {
			left[p.Team] = append(left[p.Team], id64(p))
		}
	}
	for me, foe := range map[common.Team]common.Team{common.TeamTerrorists: common.TeamCounterTerrorists, common.TeamCounterTerrorists: common.TeamTerrorists} {
		if len(left[me]) == 1 && len(left[foe]) >= 2 && s.last[me] == nil {
			s.last[me] = &lastMan{id: left[me][0], n: len(left[foe]), k: t}
		}
	}
}

func (s *scanner) frame(t int) {
	if t <= s.lastT {
		return
	}
	s.lastT = t
	s.settle(t - 2)
	for _, p := range s.p.GameState().Participants().Playing() {
		m := s.mover(p)
		if !p.IsAlive() {
			s.stop(p, m)
			m.alive, m.air, m.scoped = false, 0, 0
			continue
		}
		pos := p.Position()
		dt := float64(t-m.tick) / s.rate
		if !m.alive || dt <= 0 || dt > 0.2 {
			m.x, m.y, m.z, m.vz, m.speed, m.tick, m.alive, m.hops = pos.X, pos.Y, pos.Z, 0, 0, t, true, 0
			continue
		}
		dx, dy, dz := pos.X-m.x, pos.Y-m.y, pos.Z-m.z
		vz, speed := dz/dt, math.Hypot(dx, dy)/dt
		if math.Abs(dx)+math.Abs(dy)+math.Abs(dz) > 200 {
			vz, speed, m.hops = 0, 0, 0
		}
		m.speed += (speed - m.speed) * 0.35
		if vz < -110 {
			m.fell = t
		}
		// A hop is a fall that turns into a jump at once: no time on the ground to lose speed in.
		if vz > 150 && m.vz <= 150 {
			if t-m.fell <= s.ticks(0.07) && m.speed > 215 && t-m.hop > s.ticks(0.3) {
				if m.hops == 0 || t-m.hop > s.ticks(1.05) {
					s.stop(p, m)
					m.hops, m.from, m.top, m.places, m.way = 0, t, 0, nil, nil
				}
				m.hops++
				m.hop = t
				m.passes(placeOf(p))
				m.way = append(m.way, whole(pos.X, pos.Y, pos.Z))
				m.top = math.Max(m.top, m.speed)
			} else if t-m.fell > s.ticks(0.07) {
				s.stop(p, m)
				m.hops = 0
			}
		}
		if m.hops > 0 {
			m.top = math.Max(m.top, m.speed)
			if t-m.hop > s.ticks(1.05) || m.speed < 150 {
				s.stop(p, m)
			}
		}
		if p.IsAirborne() {
			if m.air == 0 {
				m.air = t
			}
		} else {
			m.air = 0
		}
		if p.IsScoped() {
			if m.scoped == 0 {
				m.scoped = t
			}
		} else {
			m.scoped = 0
		}
		m.x, m.y, m.z, m.vz, m.tick = pos.X, pos.Y, pos.Z, vz, t
		if s.sight {
			m.track = append(m.track, sample{t, [6]float32{tenth(pos.X), tenth(pos.Y), tenth(pos.Z), eyes(p), tenth(float64(p.ViewDirectionX())), tenth(float64(p.ViewDirectionY()))}})
			// Tidied up now and then rather than at every tick.
			if n := s.ticks(before) + 8; len(m.track) > 4*n {
				m.track = append(m.track[:0], m.track[len(m.track)-n:]...)
			}
			if n := 64; len(m.shots) > 4*n {
				m.shots = append(m.shots[:0], m.shots[len(m.shots)-n:]...)
			}
		}
		m.views[t%64] = [3]float64{float64(p.ViewDirectionX()), float64(p.ViewDirectionY()), float64(t)}
	}
}

// stop ends a run of hops.
func (s *scanner) stop(p *common.Player, m *mover) {
	if m.hops >= 3 && !s.p.GameState().IsWarmupPeriod() {
		s.feats = append(s.feats, scanFeat{T: "bhop", P: num(id64(p)), K: m.from, E: m.hop, N: m.hops, R: s.round, S: int(m.top), Z: m.places, At: m.way})
	}
	m.hops = 0
}

func scan(f io.Reader, out io.Writer, sight bool) error {
	c := config()
	p := dem.NewParserWithConfig(f, c)
	defer p.Close()
	s := &scanner{p: p, rate: 64, sight: sight, moves: map[uint64]*mover{}, names: map[uint64]string{}, last: map[common.Team]*lastMan{}, round: 1}
	// The recorder reads the header; its events go nowhere here.
	r := newHeader(stream.NewWriter(io.Discard))
	watchHeader(p, r)
	s.handlers()
	problem := ""
	func() {
		defer func() {
			if e := recover(); e != nil {
				problem = "damaged"
			}
		}()
		for {
			more, err := p.ParseNextFrame()
			if t := p.TickRate(); t > 1 {
				s.rate = t
			}
			if err != nil {
				problem = err.Error()
			}
			if err != nil || !more {
				return
			}
		}
	}()
	s.settle(math.MaxInt)
	s.close()
	sort.SliceStable(s.feats, func(i, j int) bool { return s.feats[i].K < s.feats[j].K })
	count, died := map[string]int{}, map[string]int{}
	for _, k := range s.kills {
		count[k.A]++
		died[k.V]++
	}
	var players []scanPlayer
	for id, name := range s.names {
		if n := num(id); count[n]+died[n] > 0 {
			players = append(players, scanPlayer{n, name, count[n], died[n]})
		}
	}
	sort.Slice(players, func(i, j int) bool { return players[i].Kills > players[j].Kills })
	gs := p.GameState()
	score := []int{0, 0}
	if gs.TeamTerrorists() != nil && gs.TeamCounterTerrorists() != nil && gs.TeamTerrorists().Entity != nil {
		score = []int{gs.TeamTerrorists().Score(), gs.TeamCounterTerrorists().Score()}
	}
	return json.NewEncoder(out).Encode(map[string]any{"map": r.mapName, "rate": math.Round(s.rate), "last": s.lastT, "score": score, "players": players, "kills": s.kills, "feats": s.feats, "error": problem})
}
