package testkit_test

import (
	"context"
	"fmt"
	"sync"
	"testing"

	idealis "github.com/mizchi/idealis/adapters/go"
	"github.com/mizchi/idealis/adapters/go/testkit"
)

// Shared finite models live with the stdio Driver specs; the testkit reuses them read-only.
const specs = "../../../crates/idealis-cli/tests/specs/stdio-driver"

const (
	repoWasm = "../../../" + testkit.CoreWasmPath
	repoCLI  = "../../../" + testkit.CLIPath
)

var shared struct {
	once sync.Once
	core *idealis.Core
	err  error
}

// core shares one instance across tests: instantiating the Wasm takes about a second.
// Tests do not run in parallel, so the single-operation Core is never contended.
func core(t *testing.T) *idealis.Core {
	t.Helper()
	shared.once.Do(func() { shared.core, shared.err = testkit.LoadCore(context.Background(), repoWasm) })
	if shared.err != nil {
		t.Fatal(shared.err)
	}
	return shared.core
}

func suite(t *testing.T, name string) *testkit.Suite {
	t.Helper()
	return testkit.NewSuite(t, core(t), testkit.Artifact(t, specs, name))
}

// counter returns Drivers for a Go implementation of the bounded counter (0..3).
// dropDec makes a broken implementation that ignores "dec".
func counter(dropDec bool) func() idealis.Driver {
	return func() idealis.Driver {
		n := 0
		return idealis.Driver{
			Reset: func(context.Context) (idealis.Value, error) { n = 0; return idealis.ValueOf(n) },
			Step: func(_ context.Context, action idealis.Value) (idealis.Value, error) {
				name, err := testkit.StringOf(action)
				if err != nil {
					return nil, err
				}
				switch name {
				case "inc":
					n++
				case "dec":
					if !dropDec {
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

// coin returns StringDriver-based Drivers whose flips follow a fixed sequence.
func coin(flips ...string) func() idealis.Driver {
	return func() idealis.Driver {
		next := 0
		return testkit.StringDriver(
			func() (string, error) { return "start", nil },
			func(action string) (string, error) {
				switch action {
				case "flip":
					side := flips[next%len(flips)]
					next++
					return side, nil
				case "take-h", "take-t":
					return "start", nil
				}
				return "", fmt.Errorf("unknown action %q", action)
			},
		)
	}
}

func values(t *testing.T, inputs ...any) []idealis.Value {
	t.Helper()
	out := make([]idealis.Value, len(inputs))
	for i, input := range inputs {
		v, err := idealis.ValueOf(input)
		if err != nil {
			t.Fatal(err)
		}
		out[i] = v
	}
	return out
}
