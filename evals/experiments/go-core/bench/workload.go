package main

import (
	"context"
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"strconv"
	"time"

	idealis "github.com/mizchi/idealis/adapters/go"
	"github.com/mizchi/idealis/adapters/go/testkit"
)

type workload struct {
	Name     string
	Artifact []byte
	Paths    [][]idealis.Value
	Bound    int
	DropDec  bool
}

// ringArtifact is a bounded counter 0..bound with inc / dec / read, in the
// modelt.finite-model v1 layout the TS compiler emits.
func ringArtifact(bound int) []byte {
	str := func(text string) map[string]string { return map[string]string{"type": "string", "value": text} }
	num := func(n int) map[string]string { return map[string]string{"type": "int", "value": strconv.Itoa(n)} }
	type transition struct {
		Action      any    `json:"action"`
		Target      string `json:"target"`
		Observation any    `json:"observation"`
	}
	states := []map[string]any{}
	for n := 0; n <= bound; n++ {
		transitions := []transition{}
		if n < bound {
			transitions = append(transitions, transition{str("inc"), strconv.Itoa(n + 1), num(n + 1)})
		}
		if n > 0 {
			transitions = append(transitions, transition{str("dec"), strconv.Itoa(n - 1), num(n - 1)})
		}
		transitions = append(transitions, transition{str("read"), strconv.Itoa(n), num(n)})
		states = append(states, map[string]any{"key": strconv.Itoa(n), "violations": []string{}, "transitions": transitions})
	}
	bytes, err := json.Marshal(map[string]any{
		"format": "modelt.finite-model", "version": 1, "name": "ring-counter",
		"initial": []map[string]any{{"key": "0", "observation": num(0)}},
		"states":  states,
	})
	if err != nil {
		panic(err)
	}
	return bytes
}

func workloads(specs string) ([]workload, error) {
	counter, err := os.ReadFile(filepath.Join(specs, "counter.json"))
	if err != nil {
		return nil, err
	}
	counterGraph, err := testkit.ParseGraph(counter)
	if err != nil {
		return nil, err
	}
	ring := ringArtifact(255)
	ringGraph, err := testkit.ParseGraph(ring)
	if err != nil {
		return nil, err
	}
	ringPaths := ringGraph.RandomWalks(testkit.WalkOptions{Seed: 1, Cases: 200, MinLength: 48, MaxLength: 64})
	return []workload{
		{Name: "counter-edges", Artifact: counter, Paths: counterGraph.EdgeCoverPaths(), Bound: 3},
		{Name: "counter-walks", Artifact: counter, Paths: counterGraph.RandomWalks(testkit.WalkOptions{Seed: 1, Cases: 200, MinLength: 16, MaxLength: 32}), Bound: 3},
		{Name: "ring-walks", Artifact: ring, Paths: ringPaths, Bound: 255},
		{Name: "ring-negative", Artifact: ring, Paths: ringPaths, Bound: 255, DropDec: true},
	}, nil
}

// timed accumulates the time spent inside Driver callbacks (the SUT side).
type timed struct{ driver time.Duration }

func (clock *timed) newDriver(load workload) func() idealis.Driver {
	return func() idealis.Driver {
		n := 0
		return idealis.Driver{
			Reset: func(context.Context) (idealis.Value, error) {
				started := time.Now()
				defer func() { clock.driver += time.Since(started) }()
				n = 0
				return idealis.ValueOf(n)
			},
			Step: func(_ context.Context, action idealis.Value) (idealis.Value, error) {
				started := time.Now()
				defer func() { clock.driver += time.Since(started) }()
				name, err := testkit.StringOf(action)
				if err != nil {
					return nil, err
				}
				switch name {
				case "inc":
					if n < load.Bound {
						n++
					}
				case "dec":
					if !load.DropDec && n > 0 {
						n--
					}
				case "read":
				default:
					return nil, fmt.Errorf("unknown action %q", name)
				}
				return idealis.ValueOf(n)
			},
		}
	}
}
