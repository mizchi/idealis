package idealis_test

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"os"
	"reflect"
	"testing"

	idealis "github.com/mizchi/idealis/adapters/go"
)

func assertJSONEqual(t *testing.T, actual, expected any) {
	t.Helper()
	decode := func(input any) any {
		encoded, err := json.Marshal(input)
		if err != nil {
			t.Fatal(err)
		}
		var output any
		// Portable integers remain tagged decimal strings; only small protocol counters are numbers.
		if err := json.Unmarshal(encoded, &output); err != nil {
			t.Fatal(err)
		}
		return output
	}
	if !reflect.DeepEqual(decode(actual), decode(expected)) {
		t.Fatalf("got %+v, want %+v", actual, expected)
	}
}

// The same TS-generated verdicts must hold for a freshly compiled core and for one
// whose machine code was written to, then read back from, a compilation cache dir.
func TestTSFiniteModelsAndHostTapes(t *testing.T) {
	dir := t.TempDir()
	cores := []struct {
		name string
		core func(*testing.T) *idealis.Core
	}{
		{"compiled", compiledCore},
		{"cache-fill", func(t *testing.T) *idealis.Core {
			core := cachedCore(t, cacheDir(t, dir))
			if entries, err := os.ReadDir(dir); err != nil || len(entries) == 0 {
				t.Fatalf("compiled core was not written to the cache dir: %v", err)
			}
			return core
		}},
		// A fresh Cache on the same dir stands for a later process: it loads, not compiles.
		{"cache-load", func(t *testing.T) *idealis.Core { return cachedCore(t, cacheDir(t, dir)) }},
	}
	for _, entry := range cores {
		t.Run(entry.name, func(t *testing.T) { checkTSFixtures(t, entry.core(t)) })
	}
}

func cacheDir(t *testing.T, dir string) *idealis.Cache {
	t.Helper()
	cache, err := idealis.NewCacheDir(dir)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = cache.Close(context.Background()) })
	return cache
}

func checkTSFixtures(t *testing.T, core *idealis.Core) {
	t.Helper()
	bytes, err := os.ReadFile("../../.artifacts/go/fixtures.json")
	if err != nil {
		t.Fatalf("run just go-test to prepare TS fixtures: %v", err)
	}
	var fixture struct {
		Version    uint32
		WasmSha256 string
		Batches    []struct {
			Name  string
			Model json.RawMessage
			Cases []struct {
				History  idealis.Trace
				Expected idealis.Result
			}
		}
		Host struct {
			Tape     json.RawMessage
			Snapshot idealis.Value
		}
		Candidates []struct {
			Length uint32
			Ranges []idealis.DeletionRange
		}
	}
	if err := json.Unmarshal(bytes, &fixture); err != nil {
		t.Fatal(err)
	}
	wasm, err := os.ReadFile("../../crates/idealis-core/target/wasm32-unknown-unknown/release/idealis_core.wasm")
	if err != nil {
		t.Fatal(err)
	}
	digest := sha256.Sum256(wasm)
	if fixture.Version != 1 || fixture.WasmSha256 != hex.EncodeToString(digest[:]) {
		t.Fatal("fixture belongs to a different core")
	}
	ctx := context.Background()
	comparisons := 0
	for _, batch := range fixture.Batches {
		t.Run(batch.Name, func(t *testing.T) {
			traces := make([]idealis.Trace, len(batch.Cases))
			for index, entry := range batch.Cases {
				traces[index] = entry.History
			}
			results, err := core.CheckHistories(ctx, batch.Model, traces)
			if err != nil {
				t.Fatal(err)
			}
			if len(results) != len(batch.Cases) {
				t.Fatal("missing result")
			}
			for index, entry := range batch.Cases {
				assertJSONEqual(t, results[index], entry.Expected)
				comparisons++
				position, disposed := 0, 0
				driver := idealis.Driver{
					Reset: func(context.Context) (idealis.Value, error) { position = 0; return entry.History.Initial, nil },
					Step: func(_ context.Context, action idealis.Value) (idealis.Value, error) {
						if position >= len(entry.History.Steps) {
							t.Fatal("unexpected SUT step")
						}
						step := entry.History.Steps[position]
						assertJSONEqual(t, action, step.Action)
						position++
						return step.Observation, nil
					},
					Dispose: func(context.Context) error { disposed++; return nil },
				}
				actions := make([]idealis.Value, len(entry.History.Steps))
				for index, step := range entry.History.Steps {
					actions[index] = step.Action
				}
				result, err := core.CheckFinite(ctx, batch.Model, driver, actions)
				if err != nil {
					t.Fatal(err)
				}
				assertJSONEqual(t, result, entry.Expected)
				if disposed != 1 {
					t.Fatal("finite driver leaked")
				}
				comparisons++
			}
		})
	}
	snapshot, err := core.ReplayHost(ctx, fixture.Host.Tape)
	if err != nil {
		t.Fatal(err)
	}
	assertJSONEqual(t, snapshot, fixture.Host.Snapshot)
	for _, entry := range fixture.Candidates {
		ranges, err := core.DeletionCandidates(ctx, entry.Length)
		if err != nil {
			t.Fatal(err)
		}
		assertJSONEqual(t, ranges, entry.Ranges)
	}
	if comparisons != 18 {
		t.Fatalf("missing comparisons: %d", comparisons)
	}
	t.Logf("%d full result comparisons, 17 shrink cases, one host snapshot", comparisons)
}
