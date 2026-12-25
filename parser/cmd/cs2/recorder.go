package main

import (
	"fmt"
	"math"
	"os"
	"strconv"

	dem "github.com/markus-wa/demoinfocs-golang/v5/pkg/demoinfocs"
	"github.com/markus-wa/demoinfocs-golang/v5/pkg/demoinfocs/common"
	"github.com/markus-wa/demoinfocs-golang/v5/pkg/demoinfocs/events"

	"demoweb/parser/stream"
)

type recorder struct {
	p       dem.Parser
	w       *stream.Writer
	slotOf  map[uint64]int
	known   []playerInfo
	weapons map[common.EquipmentType]uint8
	inv     []string
	row     []stream.Sample
	tick    int
	lastT   int
	mapName string
	bomb    string
	flights map[int64]*flight
	fires   map[int64]int
	score   [2]int
	rounds  int
	items   map[stream.Item]int // looks already reported, with their numbers
	held    []heldItem
	acts    []act
	falls   []fall
	loose   map[int]*loose
	clouds  map[int64]int // smokes whose shape has been reported, and how often
	look    []look
}

type heldItem struct {
	weapon *common.Equipment
	item   int
	next   int // tick of the next check
	zoom   int // how far the scope is zoomed in
}

// What a weapon in hand is doing, numbered the way CS2 does.
const (
	actDeploy      = 11
	actIdle        = 50
	actShoot       = 100
	actPin         = 200
	actReady       = 201
	actThrow       = 202
	actPlant       = 300
	actKnife       = 501
	actKnifeHeavy  = 503
	actReload      = 800
	actSilencerOn  = 600
	actSilencerOff = 601
	actInspect     = 1000
)

// fall is what a player's last hit did: the moment of death, and whether the push has been reported.
type fall struct {
	tick int
	told bool
}

// loose is a weapon lying or tumbling about: position and angles, as they are and as last reported.
type loose struct {
	now, sent [6]float64
	at        int // tick of the last report
	seen      int
}

type act struct {
	weapon int // entity number
	code   int
	stamp  float64
	off    bool // the silencer is off
	fired  int  // tick of the last shot, throw or swing
	heavy  int  // tick of the last heavy knife hit
	seen   int  // last shot that was reported
	punch  punch
}

// punch is what shakes a player's view: at, in seconds, is when the values were true.
type punch struct{ x, y, at float64 }

// Shares and rates of CS recoil: the view jumps by a part of what the aim is thrown by, and settles this fast.
const (
	viewShare = 0.055
	viewDecay = 18
)

type look struct {
	agent  string
	gloves stream.Item
	next   int
}

type playerInfo struct {
	name string
	team common.Team
}

type flight struct {
	kind string
	slot int
	path [][4]float64
}

func newRecorder(p dem.Parser, w *stream.Writer) *recorder {
	r := &recorder{
		p: p, w: w,
		slotOf:  map[uint64]int{},
		weapons: map[common.EquipmentType]uint8{},
		flights: map[int64]*flight{},
		fires:   map[int64]int{},
		items:   map[stream.Item]int{},
		loose:   map[int]*loose{},
		clouds:  map[int64]int{},
		lastT:   math.MinInt32,
		score:   [2]int{-1, -1},
	}
	r.weapon(common.EqUnknown)
	r.handlers()
	return r
}

// newHeader makes a recorder that only learns the name of the map.
func newHeader(w *stream.Writer) *recorder { return &recorder{w: w} }

func round1(v float64) float64 { return math.Round(v*10) / 10 }

func clamp8(v int) uint8 {
	if v < 0 {
		return 0
	}
	if v > 255 {
		return 255
	}
	return uint8(v)
}

func (r *recorder) weapon(t common.EquipmentType) uint8 {
	if id, ok := r.weapons[t]; ok {
		return id
	}
	id := uint8(len(r.weapons))
	r.weapons[t] = id
	r.w.Event("weapon", r.tick, map[string]any{"id": id, "eq": int(t), "name": t.String()})
	return id
}

func (r *recorder) weaponOf(e *common.Equipment) uint8 {
	if e == nil {
		return 0
	}
	return r.weapon(e.Type)
}

// slot gives each participant a stable row, also across reconnects.
func (r *recorder) slot(p *common.Player) int {
	if p == nil {
		return -1
	}
	key := p.SteamID64
	if key == 0 {
		key = 1<<63 | uint64(p.UserID)
	}
	i, ok := r.slotOf[key]
	if !ok {
		i = len(r.known)
		r.slotOf[key] = i
		r.known = append(r.known, playerInfo{})
		r.inv = append(r.inv, "")
		r.held = append(r.held, heldItem{item: -1})
		r.acts = append(r.acts, act{})
		r.falls = append(r.falls, fall{})
		r.look = append(r.look, look{})
		r.row = append(r.row, stream.Sample{})
	}
	if k := r.known[i]; k.name != p.Name || k.team != p.Team {
		r.known[i] = playerInfo{p.Name, p.Team}
		r.w.Event("player", r.tick, map[string]any{
			"slot": i, "name": p.Name, "team": int(p.Team), "bot": p.IsBot,
			"steam": strconv.FormatUint(p.SteamID64, 10),
		})
	}
	return i
}

func vec(x, y, z float64) []float64 { return []float64{round1(x), round1(y), round1(z)} }

func (r *recorder) handlers() {
	p, w := r.p, r.w
	ev := func(kind string, f map[string]any) { w.Event(kind, r.now(), f) }

	p.RegisterEventHandler(func(events.FrameDone) { r.frame() })

	p.RegisterEventHandler(func(e events.Kill) {
		ev("kill", map[string]any{
			"a": r.slot(e.Killer), "v": r.slot(e.Victim), "s": r.slot(e.Assister), "w": r.weaponOf(e.Weapon),
			"hs": e.IsHeadshot, "wall": e.PenetratedObjects > 0, "smoke": e.ThroughSmoke,
			"noscope": e.NoScope, "blind": e.AttackerBlind, "fa": e.AssistedFlash,
		})
	})
	p.RegisterEventHandler(func(e events.WeaponFire) {
		if e.Shooter != nil && e.Weapon != nil {
			slot := r.slot(e.Shooter)
			r.acts[slot].fired = r.now()
			ev("fire", map[string]any{"p": slot, "w": r.weaponOf(e.Weapon)})
		}
	})
	p.RegisterEventHandler(func(e events.Footstep) {
		if e.Player != nil {
			ev("step", map[string]any{"p": r.slot(e.Player)})
		}
	})
	p.RegisterEventHandler(func(e events.PlayerHurt) {
		if e.Attacker != nil && e.Weapon != nil && e.Weapon.Type == common.EqKnife && e.HealthDamage > 50 {
			r.acts[r.slot(e.Attacker)].heavy = r.now()
		}
		ev("hurt", map[string]any{
			"a": r.slot(e.Attacker), "v": r.slot(e.Player), "w": r.weaponOf(e.Weapon),
			"d": e.HealthDamageTaken, "g": int(e.HitGroup),
		})
	})
	p.RegisterEventHandler(func(e events.PlayerFlashed) {
		if e.Player != nil {
			ev("flashed", map[string]any{"v": r.slot(e.Player), "a": r.slot(e.Attacker), "s": round1(e.FlashDuration().Seconds())})
		}
	})

	grenade := func(kind string, g events.GrenadeEvent) {
		ev(kind, map[string]any{
			"id": g.GrenadeEntityID, "p": r.slot(g.Thrower),
			"pos": vec(g.Position.X, g.Position.Y, g.Position.Z),
		})
	}
	p.RegisterEventHandler(func(e events.HeExplode) { grenade("he", e.GrenadeEvent) })
	p.RegisterEventHandler(func(e events.FlashExplode) { grenade("flash", e.GrenadeEvent) })
	p.RegisterEventHandler(func(e events.SmokeStart) { grenade("smoke", e.GrenadeEvent) })
	p.RegisterEventHandler(func(e events.SmokeExpired) { grenade("smoke_end", e.GrenadeEvent) })
	p.RegisterEventHandler(func(e events.DecoyStart) { grenade("decoy", e.GrenadeEvent) })
	p.RegisterEventHandler(func(e events.DecoyExpired) { grenade("decoy_end", e.GrenadeEvent) })
	p.RegisterEventHandler(func(e events.InfernoExpired) {
		id := e.Inferno.UniqueID()
		if _, ok := r.fires[id]; ok {
			delete(r.fires, id)
			ev("fire_end", map[string]any{"id": strconv.FormatInt(id, 36)})
		}
	})
	p.RegisterEventHandler(func(e events.GrenadeProjectileDestroy) { r.landed(e.Projectile) })

	bomb := func(kind string, pl *common.Player, site events.Bombsite) {
		f := map[string]any{"p": r.slot(pl)}
		if site != 0 {
			f["site"] = string(rune(site))
		}
		ev(kind, f)
	}
	p.RegisterEventHandler(func(e events.BombPlantBegin) { bomb("plant_begin", e.Player, e.Site) })
	p.RegisterEventHandler(func(e events.BombPlantAborted) { bomb("plant_abort", e.Player, 0) })
	p.RegisterEventHandler(func(e events.BombPlanted) { bomb("planted", e.Player, e.Site) })
	p.RegisterEventHandler(func(e events.BombDefuseStart) { bomb("defuse_begin", e.Player, 0) })
	p.RegisterEventHandler(func(e events.BombDefuseAborted) { bomb("defuse_abort", e.Player, 0) })
	p.RegisterEventHandler(func(e events.BombDefused) { bomb("defused", e.Player, e.Site) })
	p.RegisterEventHandler(func(e events.BombExplode) { bomb("exploded", e.Player, e.Site) })

	p.RegisterEventHandler(func(e events.RoundStart) {
		r.rounds++
		ev("round", map[string]any{"limit": e.TimeLimit, "warmup": p.GameState().IsWarmupPeriod()})
	})
	p.RegisterEventHandler(func(events.RoundFreezetimeEnd) { ev("live", nil) })
	p.RegisterEventHandler(func(e events.RoundEnd) {
		ev("round_end", map[string]any{"win": int(e.Winner), "why": int(e.Reason)})
	})
	p.RegisterEventHandler(func(events.MatchStart) { ev("match", nil) })
	p.RegisterEventHandler(func(e events.ChatMessage) {
		if e.Sender != nil {
			ev("chat", map[string]any{"p": r.slot(e.Sender), "text": e.Text})
		}
	})
}

func (r *recorder) now() int {
	if t := r.p.GameState().IngameTick(); t > 0 {
		r.tick = t
	}
	return r.tick
}

func (r *recorder) landed(g *common.GrenadeProjectile) {
	if g == nil {
		return
	}
	id := g.UniqueID()
	f := r.flights[id]
	if f == nil || len(f.path) < 2 {
		delete(r.flights, id)
		return
	}
	delete(r.flights, id)
	r.w.Event("nade", int(f.path[0][0]), map[string]any{"kind": f.kind, "p": f.slot, "path": f.path})
}

func (r *recorder) frame() {
	gs := r.p.GameState()
	tick := r.now()
	if tick <= r.lastT {
		return // several demo frames can share one tick
	}
	r.lastT = tick
	carrier := gs.Bomb().Carrier

	for i := range r.row {
		r.row[i] = stream.Sample{}
	}
	for _, pl := range gs.Participants().Playing() {
		i := r.slot(pl)
		r.sample(&r.row[i], pl, carrier == pl)
		if (tick+i)%4 == 0 || r.inv[i] == "" {
			r.inventory(i, pl)
		}
		r.appearance(i, pl)
		r.action(i, pl)
		r.fell(i, pl)
	}
	r.world(gs, tick, carrier)
	r.lying(gs)
	if err := r.w.Frame(tick, r.row); err != nil {
		// The viewer closed the pipe.
		os.Exit(3)
	}
}

func (r *recorder) sample(s *stream.Sample, pl *common.Player, bomb bool) {
	s.Flags = stream.FlagPresent
	s.Extra = uint8(pl.Team) & 3
	pos := pl.Position()
	s.X, s.Y, s.Z = float32(pos.X), float32(pos.Y), float32(pos.Z)
	s.Yaw, s.Pitch = pl.ViewDirectionX(), pl.ViewDirectionY()
	s.HP, s.Armor = clamp8(pl.Health()), clamp8(pl.Armor())
	if m := pl.Money(); m > 0 {
		s.Money = uint16(min(m, 65535))
	}
	set := func(on bool, bit uint8) {
		if on {
			s.Flags |= bit
		}
	}
	extra := func(on bool, bit uint8) {
		if on {
			s.Extra |= bit
		}
	}
	extra(bomb, stream.ExtraBomb)
	extra(pl.IsBot, stream.ExtraBot)
	if !pl.IsAlive() {
		return
	}
	s.Flags |= stream.FlagAlive
	duck := pl.IsDucking()
	set(duck, stream.FlagDucking)
	set(pl.IsAirborne(), stream.FlagAirborne)
	set(pl.IsScoped(), stream.FlagScoped)
	set(pl.IsWalking(), stream.FlagWalking)
	set(pl.IsDefusing, stream.FlagDefusing)
	set(pl.HasHelmet(), stream.FlagHelmet)
	extra(pl.HasDefuseKit(), stream.ExtraKit)
	extra(pl.IsPlanting, stream.ExtraPlanting)
	extra(pl.IsReloading, stream.ExtraReloading)
	extra(onLadder(pl), stream.ExtraLadder)
	s.Duck = duckAmount(pl, duck)
	if left := pl.FlashDurationTimeRemaining().Seconds(); left > 0 {
		s.Flash = clamp8(int(math.Ceil(left * 25)))
	}
	if w := pl.ActiveWeapon(); w != nil {
		s.Weapon = r.weapon(w.Type)
		s.Ammo, s.Reserve = clamp8(w.AmmoInMagazine()), clamp8(w.AmmoReserve())
	}
}

// fell reports the push that threw a dead player's body, once per death.
func (r *recorder) fell(i int, pl *common.Player) {
	f := &r.falls[i]
	if pl.IsAlive() {
		*f = fall{}
		return
	}
	if f.tick == 0 {
		f.tick = r.tick
	}
	if f.told || r.tick-f.tick > 64 {
		return
	}
	if push, speed, ok := pushOf(pl); ok {
		f.told = true
		e := map[string]any{"p": i, "f": vec(push[0], push[1], push[2])}
		if speed != nil {
			e["v"] = vec(speed[0], speed[1], speed[2])
		}
		r.w.Event("rag", r.tick, e)
	}
}

// lying follows the weapons nobody holds.
func (r *recorder) lying(gs dem.GameState) {
	for _, w := range gs.Weapons() {
		if w.Entity == nil || w.Owner != nil {
			continue
		}
		id := w.Entity.ID()
		l := r.loose[id]
		if l != nil && r.tick-l.at > 48 && (r.tick+id)%8 != 0 {
			// Most weapons on the ground lie still: those are looked at less often.
			l.seen = r.tick
			continue
		}
		now, ok := layOf(w)
		if !ok {
			continue
		}
		first := l == nil
		if first {
			l = &loose{}
			r.loose[id] = l
		}
		l.now, l.seen = now, r.tick
		far, turned := 0.0, 0.0
		for k := 0; k < 3; k++ {
			far = math.Max(far, math.Abs(now[k]-l.sent[k]))
			turned = math.Max(turned, math.Abs(now[k+3]-l.sent[k+3]))
		}
		if !first && (r.tick-l.at < 2 || (far < 0.1 && turned < 1)) {
			continue
		}
		l.sent, l.at = now, r.tick
		s := make([]float64, 6)
		for k := range s {
			s[k] = round1(now[k])
		}
		e := map[string]any{"id": id, "s": s}
		if first {
			e["w"], e["i"] = r.weapon(w.Type), r.item(itemOf(w))
		}
		r.w.Event("lay", r.tick, e)
	}
	for id, l := range r.loose {
		if l.seen != r.tick {
			delete(r.loose, id)
			r.w.Event("lay_end", r.tick, map[string]any{"id": id})
		}
	}
}

// recoil reports how hard each shot throws the aim, in degrees per second, and how hits taken shake the view, in degrees.
func (r *recorder) recoil(i int, pl *common.Player, a *act) {
	x, y, shot := throwOf(a, pl, r.tick)
	if x == 0 && y == 0 {
		return
	}
	f := map[string]any{"p": i, "x": math.Round(x*1000) / 1000, "y": math.Round(y*1000) / 1000}
	if !shot {
		f["h"] = 1
	}
	r.w.Event("kick", r.tick, f)
}

// action reports what the weapon in a player's hands starts to do: this is what the animations follow.
func (r *recorder) action(i int, pl *common.Player) {
	a := &r.acts[i]
	if !pl.IsAlive() {
		*a = act{}
		return
	}
	r.recoil(i, pl, a)
	w := pl.ActiveWeapon()
	if w == nil || w.Entity == nil {
		return
	}
	code, stamp, strength, off := animState(a, pl, w, r.tick)
	if w.Entity.ID() == a.weapon && code == a.code && stamp == a.stamp && off == a.off {
		return
	}
	a.weapon, a.code, a.stamp, a.off = w.Entity.ID(), code, stamp, off
	f := map[string]any{"p": i, "s": code}
	if code >= actPin && code <= actThrow {
		f["h"] = round1(strength)
	}
	if off {
		f["off"] = 1
	}
	r.w.Event("act", r.tick, f)
}

// appearance reports the skin of the weapon in hand, and the player's agent and gloves, whenever they change.
func (r *recorder) appearance(i int, pl *common.Player) {
	if !pl.IsAlive() {
		return
	}
	// Attributes can arrive a little later than the item itself, so everything is checked again once per second.
	h, w := &r.held[i], pl.ActiveWeapon()
	z := 0
	if w != nil && w.Entity != nil && pl.IsScoped() {
		z = max(1, int(w.ZoomLevel()))
	}
	if z != h.zoom {
		h.zoom = z
		r.w.Event("zoom", r.tick, map[string]any{"p": i, "z": z})
	}
	if w != nil && w.Entity != nil && (h.weapon != w || r.tick >= h.next) {
		h.weapon, h.next = w, r.tick+64
		if id := r.item(itemOf(w)); id != h.item {
			h.item = id
			r.w.Event("hold", r.tick, map[string]any{"p": i, "i": id})
		}
	}
	l := &r.look[i]
	if r.tick < l.next {
		return
	}
	l.next = r.tick + 64
	if agent, gloves := lookOf(pl); agent != l.agent || gloves != l.gloves {
		l.agent, l.gloves = agent, gloves
		f := map[string]any{"p": i, "agent": agent}
		if gloves.Def > 0 {
			f["gloves"] = gloves.Fields()
		}
		r.w.Event("look", r.tick, f)
	}
}

func (r *recorder) item(it stream.Item) int {
	id, ok := r.items[it]
	if !ok {
		id = len(r.items)
		r.items[it] = id
		f := it.Fields()
		f["id"] = id
		r.w.Event("item", r.tick, f)
	}
	return id
}

// inventory reports what a player carries whenever it changes.
func (r *recorder) inventory(i int, pl *common.Player) {
	var have [256]uint8
	for _, w := range pl.Weapons() {
		if w != nil {
			have[r.weapon(w.Type)]++
		}
	}
	ids := make([]int, 0, 8)
	for id, n := range have {
		for ; n > 0; n-- {
			ids = append(ids, id)
		}
	}
	if key := fmt.Sprint(ids); key != r.inv[i] {
		r.inv[i] = key
		r.w.Event("inv", r.tick, map[string]any{"p": i, "w": ids})
	}
}

func (r *recorder) world(gs dem.GameState, tick int, carrier *common.Player) {
	if t, ct := gs.TeamTerrorists(), gs.TeamCounterTerrorists(); t != nil && ct != nil && t.Entity != nil && ct.Entity != nil {
		if s := [2]int{t.Score(), ct.Score()}; s != r.score {
			r.score = s
			r.w.Event("score", tick, map[string]any{"s": s, "names": []string{t.ClanName(), ct.ClanName()}})
		}
	}
	if carrier == nil {
		b := gs.Bomb().LastOnGroundPosition
		pos := vec(b.X, b.Y, b.Z)
		if key := fmt.Sprint(pos); key != r.bomb {
			r.bomb = key
			r.w.Event("bomb", tick, map[string]any{"pos": pos})
		}
	} else if r.bomb != "carried" {
		r.bomb = "carried"
		r.w.Event("bomb", tick, map[string]any{"p": r.slot(carrier)})
	}
	for _, g := range gs.GrenadeProjectiles() {
		if g.Entity == nil {
			continue
		}
		id := g.UniqueID()
		f := r.flights[id]
		if f == nil {
			kind := "unknown"
			if g.WeaponInstance != nil {
				kind = g.WeaponInstance.Type.String()
			}
			f = &flight{kind: kind, slot: r.slot(g.Thrower)}
			r.flights[id] = f
		}
		// The shape of a smoke grows for some seconds; the first and later states are enough to follow it.
		had := r.clouds[id]
		if at, n, color, data := cloudOf(g, func(n int) bool { return had == 0 || (had < 12 && n >= 12) || (had < 60 && n >= 60) }); n > 0 {
			r.clouds[id] = n
			r.w.Event("cloud", tick, map[string]any{"id": strconv.FormatInt(id, 36), "at": vec(at[0], at[1], at[2]), "c": color, "g": data})
		}
		pos := g.Position()
		f.add([4]float64{float64(tick), round1(pos.X), round1(pos.Y), round1(pos.Z)})
	}
	for _, inf := range gs.Infernos() {
		id := inf.UniqueID()
		last, seen := r.fires[id]
		if seen && tick-last < 16 {
			continue
		}
		var pts [][]float64
		for _, f := range inf.Fires().Active().List() {
			pts = append(pts, vec(f.X, f.Y, f.Z))
		}
		if len(pts) == 0 {
			continue
		}
		r.fires[id] = tick
		r.w.Event("burn", tick, map[string]any{"id": strconv.FormatInt(id, 36), "pts": pts})
	}
}

// add keeps one point while a grenade lies still.
func (f *flight) add(p [4]float64) {
	if n := len(f.path); n >= 2 {
		a, b := f.path[n-1], f.path[n-2]
		if a[1] == p[1] && a[2] == p[2] && a[3] == p[3] && b[1] == p[1] && b[2] == p[2] && b[3] == p[3] {
			f.path[n-1] = p
			return
		}
	}
	f.path = append(f.path, p)
}
