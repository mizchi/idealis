package idealis_test

import (
	"context"
	"os"
	"path/filepath"
	"testing"
	"time"

	idealis "github.com/mizchi/idealis/adapters/go"
)

const coreWasm = "../../crates/idealis-core/target/wasm32-unknown-unknown/release/idealis_core.wasm"

func readWasm(t *testing.T) []byte {
	t.Helper()
	wasm, err := os.ReadFile(coreWasm)
	if err != nil {
		t.Fatal(err)
	}
	return wasm
}

func cachedCore(t *testing.T, cache *idealis.Cache) *idealis.Core {
	t.Helper()
	core, err := idealis.NewWithOptions(context.Background(), readWasm(t), idealis.Options{Cache: cache})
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

func TestCacheOutlivesCoresAndRejectsBadDir(t *testing.T) {
	ctx := context.Background()
	a := cachedCore(t, testCache)
	b := cachedCore(t, testCache)
	if err := a.Close(ctx); err != nil {
		t.Fatal(err)
	}
	// Closing one Core must not release code another Core still runs.
	if _, err := b.Canonicalize(ctx, value(t, 2)); err != nil {
		t.Fatal(err)
	}
	if err := b.Close(ctx); err != nil {
		t.Fatal(err)
	}
	file := filepath.Join(t.TempDir(), "file")
	if err := os.WriteFile(file, nil, 0o600); err != nil {
		t.Fatal(err)
	}
	if _, err := idealis.NewCacheDir(file); err == nil {
		t.Fatal("a regular file was accepted as a cache dir")
	}
	// The zero Options are New, including its validation.
	if core, err := idealis.NewWithOptions(ctx, nil, idealis.Options{}); err == nil {
		_ = core.Close(ctx)
		t.Fatal("zero Options accepted a non-core module")
	}
}

// The in-memory cache must keep compiled code after the Core that compiled it closes.
// Compiling takes 1 s (17 s under -race) and instantiating about 30 ms; the margin
// here is a factor of 3, far from that gap, so scheduling noise does not decide it.
func TestCacheKeepsCompiledCodeAfterClose(t *testing.T) {
	ctx := context.Background()
	wasm := readWasm(t)
	cache := idealis.NewCache()
	t.Cleanup(func() { _ = cache.Close(ctx) })
	open := func() time.Duration {
		started := time.Now()
		core, err := idealis.NewWithOptions(ctx, wasm, idealis.Options{Cache: cache})
		if err != nil {
			t.Fatal(err)
		}
		elapsed := time.Since(started)
		if err := core.Close(ctx); err != nil {
			t.Fatal(err)
		}
		return elapsed
	}
	compiled, reused := open(), open()
	if reused*3 > compiled {
		t.Fatalf("second Core recompiled: first %v, second %v", compiled, reused)
	}
	t.Logf("first %v, second %v", compiled, reused)
}
