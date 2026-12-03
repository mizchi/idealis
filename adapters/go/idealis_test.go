package idealis_test

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"reflect"
	"testing"

	idealis "github.com/mizchi/idealis/adapters/go"
)

// testCache shares compiled code across this package's Cores: each compile takes about
// 17 s under -race. compiledCore and the cache tests still exercise uncached New.
var testCache = idealis.NewCache()

func loadCore(t *testing.T) *idealis.Core {
	t.Helper()
	return cachedCore(t, testCache)
}

func compiledCore(t *testing.T) *idealis.Core {
	t.Helper()
	core, err := idealis.New(context.Background(), readWasm(t))
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() {
		if err := core.Close(context.Background()); err != nil {
			t.Error(err)
		}
	})
	return core
}

func value(t *testing.T, input any) idealis.Value {
	t.Helper()
	result, err := idealis.ValueOf(input)
	if err != nil {
		t.Fatal(err)
	}
	return result
}

func counterModel(t *testing.T) idealis.Model {
	return idealis.Model{
		Name: "durability",
		Initial: func(context.Context) ([]idealis.Transition, error) {
			return []idealis.Transition{{Key: "0,0", State: value(t, []any{0, 0}), Observation: value(t, 0)}}, nil
		},
		Step: func(_ context.Context, states []idealis.State, action idealis.Value) ([]idealis.Transition, error) {
			var transitions []idealis.Transition
			for _, state := range states {
				var encoded struct{ Value []struct{ Value string } }
				if err := json.Unmarshal(state.State, &encoded); err != nil {
					return nil, err
				}
				var current, stored int
				if _, err := fmt.Sscan(encoded.Value[0].Value, &current); err != nil {
					return nil, err
				}
				if _, err := fmt.Sscan(encoded.Value[1].Value, &stored); err != nil {
					return nil, err
				}
				switch string(action) {
				case string(value(t, "add")):
					current++
					stored = current
				case string(value(t, "crash")):
					current = 0
				case string(value(t, "restart")):
					current = stored
				default:
					continue
				}
				transitions = append(transitions, idealis.Transition{Key: fmt.Sprintf("%d,%d", current, stored), State: value(t, []any{current, stored}), Observation: value(t, current)})
			}
			return transitions, nil
		},
	}
}

func counterDriver(t *testing.T, persist bool, disposed *int) idealis.Driver {
	var memory, disk int
	return idealis.Driver{
		Reset: func(context.Context) (idealis.Value, error) { memory, disk = 0, 0; return value(t, memory), nil },
		Step: func(_ context.Context, action idealis.Value) (idealis.Value, error) {
			switch string(action) {
			case string(value(t, "add")):
				memory++
				if persist {
					disk = memory
				}
			case string(value(t, "crash")):
				memory = 0
			case string(value(t, "restart")):
				memory = disk
			default:
				return nil, errors.New("unknown action")
			}
			return value(t, memory), nil
		},
		Dispose: func(context.Context) error { *disposed++; return nil },
	}
}

func TestConformanceAndSavedOracle(t *testing.T) {
	core := loadCore(t)
	ctx := context.Background()
	actions := []idealis.Value{value(t, "add"), value(t, "crash"), value(t, "restart")}
	for _, persist := range []bool{true, false} {
		disposed := 0
		result, err := core.Check(ctx, counterModel(t), counterDriver(t, persist, &disposed), actions)
		if err != nil {
			t.Fatal(err)
		}
		status := "matched"
		if !persist {
			status = "mismatch"
		}
		if result.Status != status || result.CheckedSteps != 3 || disposed != 1 {
			t.Fatalf("unexpected result %+v, disposed %d", result, disposed)
		}
	}
	disposed := 0
	oracle, err := core.Check(ctx, counterModel(t), counterDriver(t, true, &disposed), actions)
	if err != nil {
		t.Fatal(err)
	}
	encoded, err := json.Marshal(oracle.Trace)
	if err != nil {
		t.Fatal(err)
	}
	var saved idealis.Trace
	if err := json.Unmarshal(encoded, &saved); err != nil {
		t.Fatal(err)
	}
	broken, err := core.Replay(ctx, saved, counterDriver(t, false, &disposed))
	if err != nil {
		t.Fatal(err)
	}
	if broken.Status != "mismatch" || broken.CheckedSteps != 3 || !reflect.DeepEqual(broken.Expected, []idealis.Value{value(t, 1)}) {
		t.Fatalf("unexpected replay %+v", broken)
	}
}
