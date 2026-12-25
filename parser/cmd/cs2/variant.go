package main

import (
	"encoding/base64"
	"fmt"
	"math"
	"strconv"

	dem "github.com/markus-wa/demoinfocs-golang/v5/pkg/demoinfocs"
	"github.com/markus-wa/demoinfocs-golang/v5/pkg/demoinfocs/common"
	"github.com/markus-wa/demoinfocs-golang/v5/pkg/demoinfocs/msg"
	st "github.com/markus-wa/demoinfocs-golang/v5/pkg/demoinfocs/sendtables"

	"demoweb/parser/stream"
)

func config() dem.ParserConfig {
	c := dem.DefaultParserConfig
	c.IgnoreErrBombsiteIndexNotFound = true
	c.IgnorePacketEntitiesPanic = true
	return c
}

func watchHeader(p dem.Parser, r *recorder) {
	p.RegisterNetMessageHandler(func(m *msg.CSVCMsg_ServerInfo) {
		r.mapName = m.GetMapName()
		r.w.Event("map", 0, map[string]any{"name": r.mapName, "game": "cs2", "rate": 1 / float64(m.GetTickInterval())})
	})
}

// duckAmount is continuous in CS2, so crouching animates smoothly.
func duckAmount(pl *common.Player, ducking bool) uint8 {
	if pawn := pl.PlayerPawnEntity(); pawn != nil {
		if v, ok := pawn.PropertyValue("m_pMovementServices.m_flDuckAmount"); ok && v.Any != nil {
			return clamp8(int(v.Float() * 255))
		}
	}
	if ducking {
		return 255
	}
	return 0
}

// attributes holds the field names of an item's attribute list.
var attributes = func() (names [48][2]string) {
	for i := range names {
		names[i] = [2]string{fmt.Sprintf("m_Attributes.%04d.m_iAttributeDefinitionIndex", i), fmt.Sprintf("m_Attributes.%04d.m_iRawValue32", i)}
	}
	return names
}()

// econ reads the item fields of an entity. Weapons carry one item, pawns carry their gloves.
func econ(e st.Entity) (it stream.Item) {
	if v, ok := e.PropertyValue("m_iItemDefinitionIndex"); ok {
		it.Def = int(number(v))
	}
	for _, n := range attributes {
		id, ok := e.PropertyValue(n[0])
		if !ok || id.Any == nil {
			break
		}
		if v, ok := e.PropertyValue(n[1]); ok {
			it.Set(int(number(id)), float32(number(v)))
		}
	}
	return it
}

func number(v st.PropertyValue) float64 {
	switch n := v.Any.(type) {
	case uint64:
		return float64(n)
	case uint32:
		return float64(n)
	case int32:
		return float64(n)
	case float32:
		return float64(n)
	}
	return 0
}

func integer(e st.Entity, name string) uint64 {
	if v, ok := e.PropertyValue(name); ok {
		if n, ok := v.Any.(uint64); ok {
			return n
		}
	}
	return 0
}

func model(e st.Entity) string {
	if h := integer(e, "CBodyComponent.m_hModel"); h != 0 {
		return strconv.FormatUint(h, 10)
	}
	return ""
}

func itemOf(w *common.Equipment) stream.Item {
	it := econ(w.Entity)
	it.Model, it.Mesh = model(w.Entity), integer(w.Entity, "CBodyComponent.m_MeshGroupMask")
	return it
}

func lookOf(pl *common.Player) (agent string, gloves stream.Item) {
	pawn := pl.PlayerPawnEntity()
	if pawn == nil {
		return "", stream.Item{}
	}
	return model(pawn), econ(pawn)
}

// animState reads what the weapon is doing. CS2 records it: a number and the moment it began.
func animState(a *act, pl *common.Player, w *common.Equipment, tick int) (code int, stamp, strength float64, off bool) {
	get := func(name string) float64 {
		v, ok := w.Entity.PropertyValue(name)
		if !ok {
			return 0
		}
		if b, is := v.Any.(bool); is {
			if b {
				return 1
			}
			return 0
		}
		return number(v)
	}
	code, stamp = int(get("m_iWeaponGameplayAnimState")), get("m_flWeaponGameplayAnimStateTimestamp")
	if code >= actPin && code <= actThrow {
		strength = get("m_flThrowStrength")
	}
	if w.Type == common.EqUSP || w.Type == common.EqM4A1 {
		off = get("m_bSilencerOn") == 0
	}
	return code, stamp, strength, off
}

const moveLadder = 9

func onLadder(pl *common.Player) bool {
	if pawn := pl.PlayerPawnEntity(); pawn != nil {
		if v, ok := pawn.PropertyValue("m_MoveType"); ok {
			return number(v) == moveLadder
		}
	}
	return false
}

// throwOf finds the push of a shot. Demos keep the shake of the view with the moment it was set; the rest follows from it.
func throwOf(a *act, pl *common.Player, tick int) (x, y float64, shot bool) {
	pawn := pl.PlayerPawnEntity()
	if pawn == nil {
		return 0, 0, false
	}
	v, ok := pawn.PropertyValue("m_pCameraServices.m_vecCsViewPunchAngle")
	t, ok2 := pawn.PropertyValue("m_pCameraServices.m_nCsViewPunchAngleTick")
	if !ok || !ok2 {
		return 0, 0, false
	}
	var now punch
	switch p := v.Any.(type) {
	case []float32:
		now.x, now.y = float64(p[0]), float64(p[1])
	case [3]float32:
		now.x, now.y = float64(p[0]), float64(p[1])
	default:
		return 0, 0, false
	}
	now.at = number(t) / 128
	was := a.punch
	if now == was {
		return 0, 0, false
	}
	a.punch = now
	left := math.Exp(-math.Max(0, now.at-was.at) * viewDecay)
	x, y = now.x-was.x*left, now.y-was.y*left
	if was.at == 0 || math.Hypot(x, y) < 0.01 {
		return 0, 0, false
	}
	if a.fired > 0 && tick-a.fired <= 3 {
		return x / viewShare, y / viewShare, true
	}
	return x, y, false
}

func three(v st.PropertyValue, ok bool) ([3]float64, bool) {
	if !ok {
		return [3]float64{}, false
	}
	switch p := v.Any.(type) {
	case []float32:
		if len(p) == 3 {
			return [3]float64{float64(p[0]), float64(p[1]), float64(p[2])}, true
		}
	case [3]float32:
		return [3]float64{float64(p[0]), float64(p[1]), float64(p[2])}, true
	}
	return [3]float64{}, false
}

// pushOf returns the push of the last hit, once the body has been handed to the physics.
func pushOf(pl *common.Player) (push [3]float64, speed *[3]float64, ok bool) {
	pawn := pl.PlayerPawnEntity()
	if pawn == nil {
		return push, nil, false
	}
	if v, has := pawn.PropertyValue("m_bClientSideRagdoll"); !has || v.Any != true {
		return push, nil, false
	}
	push, ok = three(pawn.PropertyValue("m_vRagdollDamageForce"))
	return push, nil, ok
}

const nobody = 16777215

// layOf returns position and angles of a weapon on the ground.
func layOf(w *common.Equipment) (s [6]float64, ok bool) {
	if v, has := w.Entity.PropertyValue("m_hOwnerEntity"); has && number(v) != nobody {
		return s, false
	}
	p := w.Entity.Position()
	a, has := three(w.Entity.PropertyValue("CBodyComponent.m_angRotation"))
	if !has || (p.X == 0 && p.Y == 0) {
		return s, false
	}
	return [6]float64{p.X, p.Y, p.Z, a[0], a[1], a[2]}, true
}

// cloudOf returns the grid of a smoke: its middle, how often it has been updated, its colour, and the packed cells.
func cloudOf(g *common.GrenadeProjectile, wanted func(n int) bool) (at [3]float64, n int, color [3]float64, data string) {
	u, ok := g.Entity.PropertyValue("m_nVoxelUpdate")
	if !ok || number(u) == 0 || !wanted(int(number(u))) {
		return at, 0, color, ""
	}
	at, ok = three(g.Entity.PropertyValue("m_vSmokeDetonationPos"))
	size, has := g.Entity.PropertyValue("m_nVoxelFrameDataSize")
	cells, has2 := g.Entity.PropertyValue("m_VoxelFrameData")
	list, is := cells.Any.([]any)
	if !ok || !has || !has2 || !is {
		return at, 0, color, ""
	}
	color, _ = three(g.Entity.PropertyValue("m_vSmokeColor"))
	b := make([]byte, 0, int(number(size)))
	for i := 0; i < len(list) && i < int(number(size)); i++ {
		b = append(b, byte(number(st.PropertyValue{Any: list[i]})))
	}
	return at, int(number(u)), color, base64.StdEncoding.EncodeToString(b)
}
