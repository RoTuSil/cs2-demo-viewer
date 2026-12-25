// Reads how every player has set up the hands and the crosshair in front of their eyes, and nothing else. It stops as soon as everybody has been seen.
package main

import (
	"encoding/json"
	"fmt"
	"os"
	"strconv"

	dem "github.com/markus-wa/demoinfocs-golang/v5/pkg/demoinfocs"
	st "github.com/markus-wa/demoinfocs-golang/v5/pkg/demoinfocs/sendtables"
)

type own struct {
	View  *[4]float64 `json:"view,omitempty"` // angle of view, right, ahead, up
	Cross string      `json:"cross,omitempty"`
	Left  bool        `json:"left,omitempty"`
}

func number(v st.PropertyValue) float64 {
	switch x := v.Any.(type) {
	case float32:
		return float64(x)
	case float64:
		return x
	case int32:
		return float64(x)
	case uint64:
		return float64(x)
	case bool:
		if x {
			return 1
		}
	}
	return 0
}

func main() {
	if len(os.Args) < 2 {
		fmt.Fprintln(os.Stderr, "usage: own <demo> [--props]")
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
	all, seen := map[string]*own{}, map[uint64]int{}
	defer func() {
		_ = recover() // a damaged demo: what was found until then will do
		_ = json.NewEncoder(os.Stdout).Encode(all)
	}()
	for n := 0; n < 64*60*6; n++ {
		more, err := p.ParseNextFrame()
		if err != nil || !more {
			break
		}
		if n%32 != 0 {
			continue
		}
		l := p.GameState().Participants().Playing()
		full := 0
		for _, x := range l {
			if x == nil || x.SteamID64 == 0 || x.Entity == nil {
				continue
			}
			pawn := x.PlayerPawnEntity()
			if pawn == nil {
				continue
			}
			o := all[strconv.FormatUint(x.SteamID64, 10)]
			if o == nil {
				o = &own{}
				all[strconv.FormatUint(x.SteamID64, 10)] = o
			}
			if v, ok := x.Entity.PropertyValue("m_szCrosshairCodes"); ok {
				if s, ok := v.Any.(string); ok && s != "" {
					o.Cross = s
				}
			}
			if v, ok := pawn.PropertyValue("m_flViewmodelFOV"); ok && number(v) > 1 {
				a := [4]float64{number(v)}
				for i, k := range []string{"m_flViewmodelOffsetX", "m_flViewmodelOffsetY", "m_flViewmodelOffsetZ"} {
					if v, ok := pawn.PropertyValue(k); ok {
						a[i+1] = number(v)
					}
				}
				o.View = &a
			}
			if v, ok := pawn.PropertyValue("m_bLeftHanded"); ok {
				o.Left = number(v) != 0
			}
			if len(os.Args) > 2 && n == 32*20 {
				for _, e := range []st.Entity{x.Entity, pawn} {
					for _, q := range e.Properties() {
						s := q.Name()
						if len(s) > 0 && (has(s, "iewmodel") || has(s, "rosshair") || has(s, "eftHand")) {
							fmt.Fprintln(os.Stderr, s, q.Value().Any)
						}
					}
				}
			}
			seen[x.SteamID64]++
			if seen[x.SteamID64] > 40 {
				full++
			}
		}
		if len(l) >= 10 && full == len(l) {
			break
		}
	}
}

func has(s, k string) bool {
	for i := 0; i+len(k) <= len(s); i++ {
		if s[i:i+len(k)] == k {
			return true
		}
	}
	return false
}
