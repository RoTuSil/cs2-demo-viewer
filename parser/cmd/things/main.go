// Reads what becomes of the things that stand in a map: when each is there, when it is pushed or opens, and when it breaks. Nothing else.
package main

import (
	"encoding/json"
	"fmt"
	"math"
	"os"
	"strconv"

	"github.com/golang/geo/r3"
	dem "github.com/markus-wa/demoinfocs-golang/v5/pkg/demoinfocs"
	"github.com/markus-wa/demoinfocs-golang/v5/pkg/demoinfocs/events"
	st "github.com/markus-wa/demoinfocs-golang/v5/pkg/demoinfocs/sendtables"
)

// One thing from its appearance until it breaks or the round begins anew.
type life struct {
	From  int          `json:"from"`
	To    int          `json:"to"`              // 0: it is there until the next life, or the end
	Moves [][7]float64 `json:"moves,omitempty"` // tick, place, turn
	Shown [][2]int     `json:"shown,omitempty"` // from which tick on it can be seen (1) or not (0)
}
type thing struct {
	Model string     `json:"model"` // the number of the model's name, in hex
	Class string     `json:"class"`
	At    [6]float64 `json:"at"`
	Lives []*life    `json:"lives"`
}

var kinds = []string{"CDynamicProp", "CPhysicsPropMultiplayer", "CPhysicsProp", "CPhysicsBox", "CBreakable", "CBreakableProp", "CPropDoorRotating", "CFuncBrush", "CBaseDoor", "CRotDoor", "CFuncMoveLinear", "CBaseButton"}

func round(x float64) float64 { return math.Round(x*100) / 100 }

func main() {
	if len(os.Args) < 2 {
		fmt.Fprintln(os.Stderr, "usage: things <demo>")
		os.Exit(2)
	}
	f, err := os.Open(os.Args[1])
	if err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
	defer f.Close()
	p := dem.NewParser(f)
	defer p.Close()
	all, known := []*thing{}, map[string]*thing{}
	defer func() {
		_ = recover() // a damaged demo: what was found until then will do
		_ = json.NewEncoder(os.Stdout).Encode(map[string]any{"things": all})
	}()
	p.RegisterEventHandler(func(events.DataTablesParsed) {
		for _, kind := range kinds {
			c := p.ServerClasses().FindByName(kind)
			if c == nil {
				continue
			}
			c.OnEntityCreated(func(e st.Entity) { e.OnCreateFinished(func() { follow(p, e, kind, known, &all) }) })
		}
	})
	for {
		more, err := p.ParseNextFrame()
		if err != nil || !more {
			break
		}
	}
}

func follow(p dem.Parser, e st.Entity, kind string, known map[string]*thing, all *[]*thing) {
	model, ok := e.PropertyValue("CBodyComponent.m_hModel")
	if !ok {
		return
	}
	hash, _ := model.Any.(uint64)
	if hash == 0 {
		return
	}
	now := func() int { return p.GameState().IngameTick() }
	turn := func() r3.Vector {
		if v, ok := e.PropertyValue("CBodyComponent.m_angRotation"); ok && v.Any != nil {
			return v.R3Vec()
		}
		return r3.Vector{}
	}
	at, a := e.Position(), turn()
	place := [6]float64{round(at.X), round(at.Y), round(at.Z), round(a.X), round(a.Y), round(a.Z)}
	key := fmt.Sprint(hash, place)
	t := known[key]
	if t == nil {
		t = &thing{Model: strconv.FormatUint(hash, 16), Class: kind, At: place}
		known[key] = t
		*all = append(*all, t)
	}
	l := &life{From: now()}
	if n := len(t.Lives); n > 0 && t.Lives[n-1].From == l.From { // two alike at the same place
		l = t.Lives[n-1]
	} else {
		t.Lives = append(t.Lives, l)
	}
	last := place
	moved := func() {
		at, a := e.Position(), turn()
		q := [6]float64{round(at.X), round(at.Y), round(at.Z), round(a.X), round(a.Y), round(a.Z)}
		far := math.Max(math.Abs(q[0]-last[0]), math.Max(math.Abs(q[1]-last[1]), math.Abs(q[2]-last[2])))
		round := 0.0
		for i := 3; i < 6; i++ {
			round = math.Max(round, math.Abs(math.Remainder(q[i]-last[i], 360)))
		}
		if far < 0.25 && round < 0.5 || len(l.Moves) > 4000 {
			return
		}
		m := [7]float64{float64(now()), q[0], q[1], q[2], q[3], q[4], q[5]}
		if n := len(l.Moves); n > 0 && l.Moves[n-1][0] == m[0] {
			l.Moves[n-1] = m
		} else {
			// It lay still until now.
			if t := m[0] - 8; n > 0 && l.Moves[n-1][0] < t || n == 0 && float64(l.From) < t {
				l.Moves = append(l.Moves, [7]float64{m[0] - 1, last[0], last[1], last[2], last[3], last[4], last[5]})
			}
			l.Moves = append(l.Moves, m)
		}
		last = q
	}
	e.OnPositionUpdate(func(r3.Vector) { moved() })
	if q := e.Property("CBodyComponent.m_angRotation"); q != nil {
		q.OnUpdate(func(st.PropertyValue) { moved() })
	}
	if q := e.Property("m_fEffects"); q != nil {
		q.OnUpdate(func(v st.PropertyValue) {
			x, ok := v.Any.(uint64)
			if !ok {
				if y, is := v.Any.(uint32); is {
					x = uint64(y)
				}
			}
			see := 1
			if x&32 != 0 {
				see = 0
			}
			if n := len(l.Shown); n == 0 && see == 1 || n > 0 && l.Shown[n-1][1] == see {
				return
			}
			l.Shown = append(l.Shown, [2]int{now(), see})
		})
	}
	e.OnDestroy(func() {
		if l.To == 0 {
			l.To = now()
		}
	})
}
