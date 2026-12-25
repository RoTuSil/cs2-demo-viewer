package main

import (
	"fmt"
	"math"
	"path"
	"reflect"
	"strings"

	dem "github.com/markus-wa/demoinfocs-golang/v4/pkg/demoinfocs"
	"github.com/markus-wa/demoinfocs-golang/v4/pkg/demoinfocs/common"
	"github.com/markus-wa/demoinfocs-golang/v4/pkg/demoinfocs/constants"
	"github.com/markus-wa/demoinfocs-golang/v4/pkg/demoinfocs/msg"
	st "github.com/markus-wa/demoinfocs-golang/v4/pkg/demoinfocs/sendtables"

	"demoweb/parser/stream"
)

func config() dem.ParserConfig {
	c := dem.DefaultParserConfig
	c.IgnoreErrBombsiteIndexNotFound = true
	c.IgnorePacketEntitiesPanic = true
	return c
}

func watchHeader(p dem.Parser, r *recorder) {
	source = p
	p.RegisterNetMessageHandler(func(m *msg.CSVCMsg_ServerInfo) {
		r.mapName = m.GetMapName()
		r.w.Event("map", 0, map[string]any{"name": r.mapName, "game": "csgo", "rate": 1 / float64(m.GetTickInterval())})
	})
}

// duckAmount is networked in CS:GO as well.
func duckAmount(pl *common.Player, ducking bool) uint8 {
	if pl.Entity != nil {
		if prop := pl.Entity.Property("m_flDuckAmount"); prop != nil {
			return clamp8(int(prop.Value().FloatVal * 255))
		}
	}
	if ducking {
		return 255
	}
	return 0
}

const econItem = "m_AttributeManager.m_Item."

// source is the parser of this process. Models and gloves are found through it.
var source dem.Parser

func itemOf(w *common.Equipment) stream.Item { return econ(w.Entity) }

// econ reads the item fields of an entity. Attribute values are the bits of a float in an integer field.
func econ(e st.Entity) (it stream.Item) {
	get := func(name string) (int, bool) {
		p := e.Property(name)
		if p == nil {
			return 0, false
		}
		return p.Value().IntVal, true
	}
	it.Def, _ = get(econItem + "m_iItemDefinitionIndex")
	for i := 0; i < 32; i++ {
		at := fmt.Sprintf("%sm_NetworkedDynamicAttributesForDemos.m_Attributes.%03d.", econItem, i)
		id, ok := get(at + "m_iAttributeDefinitionIndex")
		if !ok || id == 0 {
			break
		}
		if v, ok := get(at + "m_iRawValue32"); ok {
			it.Set(id, math.Float32frombits(uint32(v)))
		}
	}
	if it.Kit == 0 {
		it.Kit, _ = get("m_nFallbackPaintKit")
		it.Seed, _ = get("m_nFallbackSeed")
		if p := e.Property("m_flFallbackWear"); p != nil && it.Kit > 0 {
			it.Wear = p.Value().FloatVal
		}
	}
	return it
}

// modelName looks a model number up in the demo's table of models. The library keeps that table to itself,
// so it is read by reflection; without it, players simply get the default agents.
func modelName(index int) string {
	v := reflect.ValueOf(source)
	if v.Kind() != reflect.Pointer {
		return ""
	}
	t := v.Elem().FieldByName("modelPreCache")
	if !t.IsValid() || t.Kind() != reflect.Slice || index <= 0 || index >= t.Len() {
		return ""
	}
	return t.Index(index).String()
}

func lookOf(pl *common.Player) (agent string, gloves stream.Item) {
	if pl.Entity == nil {
		return "", stream.Item{}
	}
	if p := pl.Entity.Property("m_nModelIndex"); p != nil {
		if name := modelName(p.Value().IntVal); strings.HasSuffix(name, ".mdl") {
			agent = "agent-" + strings.TrimSuffix(path.Base(strings.ToLower(name)), ".mdl")
		}
	}
	if p := pl.Entity.Property("m_hMyWearables.000"); p != nil {
		if h := p.Value().IntVal; h != constants.InvalidEntityHandle {
			if e := source.GameState().Entities()[h&constants.EntityHandleIndexMask]; e != nil {
				gloves = econ(e)
			}
		}
	}
	return agent, gloves
}

// animState works out what the weapon is doing. CS:GO demos do not name it, but the pieces are there.
func animState(a *act, pl *common.Player, w *common.Equipment, tick int) (code int, stamp, strength float64, off bool) {
	get := func(name string) float64 {
		p := w.Entity.Property(name)
		if p == nil {
			return 0
		}
		v := p.Value()
		return float64(v.IntVal) + float64(v.FloatVal)
	}
	now := float64(tick)
	if w.Type == common.EqUSP || w.Type == common.EqM4A1 {
		off = get("m_bSilencerOn") == 0
	}
	begin := func(c int) (int, float64, float64, bool) {
		if a.code == c {
			return c, a.stamp, 0, off
		}
		return c, now, 0, off
	}
	if w.Entity.ID() != a.weapon {
		a.seen = a.fired
		return actDeploy, now, 0, off
	}
	if a.fired != a.seen {
		a.seen = a.fired
		code = actShoot
		switch w.Class() {
		case common.EqClassGrenade:
			return actThrow, now, get("m_flThrowStrength"), off
		case common.EqClassEquipment:
			if w.Type == common.EqKnife {
				code = actKnife
				if a.heavy == a.fired {
					code = actKnifeHeavy
				}
			}
		}
		return code, now, 0, off
	}
	looking := false
	if p := pl.Entity.Property("m_bIsLookingAtWeapon"); p != nil {
		looking = p.Value().IntVal != 0
	}
	switch {
	case w.Class() == common.EqClassGrenade && a.code != actThrow && get("m_bPinPulled") != 0:
		return begin(actPin)
	case pl.IsPlanting && w.Type == common.EqBomb:
		return begin(actPlant)
	case pl.IsReloading:
		return begin(actReload)
	case off != a.off && !off:
		return actSilencerOn, now, 0, off
	case off != a.off:
		return actSilencerOff, now, 0, off
	case looking:
		return begin(actInspect)
	case a.code == actPin || a.code == actPlant || a.code == actReload || a.code == actInspect:
		return actIdle, now, 0, off
	}
	return a.code, a.stamp, 0, off
}

const moveLadder = 9

func onLadder(pl *common.Player) bool {
	if pl.Entity == nil {
		return false
	}
	p := pl.Entity.Property("movetype")
	return p != nil && p.Value().IntVal == moveLadder
}

const speedDecay = 4.5

// throwOf finds the push of a shot in the speed of the aim, which CS:GO demos keep.
func throwOf(a *act, pl *common.Player, tick int) (x, y float64, shot bool) {
	if pl.Entity == nil {
		return 0, 0, false
	}
	p := pl.Entity.Property("localdata.m_Local.m_aimPunchAngleVel")
	if p == nil {
		return 0, 0, false
	}
	v, was := p.Value().VectorVal, a.punch
	now := punch{v.X, v.Y, float64(tick) / 128}
	if now.x == was.x && now.y == was.y {
		return 0, 0, false
	}
	a.punch = now
	left := math.Exp(-math.Max(0, now.at-was.at) * speedDecay)
	x, y = now.x-was.x*left, now.y-was.y*left
	if a.fired == 0 || tick-a.fired > 3 || math.Hypot(x, y) < 1.5 {
		return 0, 0, false
	}
	return x, y, true
}

// pushOf finds the body of a dead player among the entities: it carries the push and the speed it started with.
func pushOf(pl *common.Player) (push [3]float64, speed *[3]float64, ok bool) {
	for _, e := range source.GameState().Entities() {
		if e.ServerClass().Name() != "CCSRagdoll" {
			continue
		}
		h, f, v := e.Property("m_hPlayer"), e.Property("m_vecForce"), e.Property("m_vecRagdollVelocity")
		if h == nil || f == nil || v == nil || h.Value().IntVal&constants.EntityHandleIndexMask != pl.EntityID {
			continue
		}
		a, b := f.Value().VectorVal, v.Value().VectorVal
		return [3]float64{a.X, a.Y, a.Z}, &[3]float64{b.X, b.Y, b.Z}, true
	}
	return push, nil, false
}

// layOf returns position and angles of a weapon on the ground.
func layOf(w *common.Equipment) (s [6]float64, ok bool) {
	h, o, a := w.Entity.Property("m_hOwnerEntity"), w.Entity.Property("m_vecOrigin"), w.Entity.Property("m_angRotation")
	if h == nil || o == nil || a == nil || h.Value().IntVal != constants.InvalidEntityHandle {
		return s, false
	}
	p, r := w.Entity.Position(), a.Value().VectorVal
	if p.X == 0 && p.Y == 0 {
		return s, false
	}
	return [6]float64{p.X, p.Y, p.Z, r.X, r.Y, r.Z}, true
}

// cloudOf is for CS2 only: CS:GO smokes are plain sprites, and their shape is worked out from the map.
func cloudOf(*common.GrenadeProjectile, func(n int) bool) (at [3]float64, n int, color [3]float64, data string) {
	return at, 0, color, ""
}
