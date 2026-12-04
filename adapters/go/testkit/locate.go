package testkit

import (
	"context"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"sync"
	"testing"

	idealis "github.com/mizchi/idealis/adapters/go"
)

// Environment variables shared with the other idealis harnesses.
const (
	EnvCoreWasm = "IDEALIS_CORE_WASM"
	EnvCLI      = "IDEALIS_CLI"
	EnvSeeds    = "PROPERTY_SEEDS"
	// EnvWazeroCache is the compilation cache dir for LoadCore, or "off" for memory only.
	// Unset means <os.UserCacheDir()>/idealis/wazero.
	EnvWazeroCache = "IDEALIS_WAZERO_CACHE"
)

// Release build locations relative to an idealis checkout.
const (
	CoreWasmPath = "crates/idealis-core/target/wasm32-unknown-unknown/release/idealis_core.wasm"
	CLIPath      = "crates/idealis-cli/target/release/idealis-cli"
)

// ErrNotFound means nothing was configured and no checkout build was found.
// Only this case is a reason to skip; a configured path that is missing is an error.
var ErrNotFound = errors.New("testkit: not found")

// FindCoreWasm resolves the core Wasm: explicit path, then IDEALIS_CORE_WASM, then
// the release build of an idealis checkout containing the working directory.
func FindCoreWasm(explicit string) (string, error) {
	return find(explicit, EnvCoreWasm, CoreWasmPath)
}

// FindCLI resolves idealis-cli: explicit path, then IDEALIS_CLI, then the release
// build of an idealis checkout containing the working directory.
func FindCLI(explicit string) (string, error) {
	return find(explicit, EnvCLI, CLIPath)
}

func find(explicit, env, relative string) (string, error) {
	for _, configured := range []struct{ path, source string }{{explicit, "explicit path"}, {os.Getenv(env), env}} {
		if configured.path == "" {
			continue
		}
		if _, err := os.Stat(configured.path); err != nil {
			return "", fmt.Errorf("testkit: %s: %w", configured.source, err)
		}
		return configured.path, nil
	}
	dir, err := os.Getwd()
	if err != nil {
		return "", err
	}
	for {
		candidate := filepath.Join(dir, relative)
		if _, err := os.Stat(candidate); err == nil {
			return candidate, nil
		}
		parent := filepath.Dir(dir)
		if parent == dir {
			return "", fmt.Errorf("%w: set %s or build %s", ErrNotFound, env, relative)
		}
		dir = parent
	}
}

var caches struct {
	sync.Mutex
	byDir map[string]*idealis.Cache
}

// CompilationCache returns the process-wide cache LoadCore uses for the current
// IDEALIS_WAZERO_CACHE setting. Compiling the core is nearly all of its start-up
// (about 1 s, 17 s under -race); with the cache, another Core in the same process
// only instantiates, and a later process loads the compiled code from the dir.
// The caches live until the process exits.
func CompilationCache() (*idealis.Cache, error) {
	dir := os.Getenv(EnvWazeroCache)
	if dir == "" {
		base, err := os.UserCacheDir()
		if err == nil {
			dir = filepath.Join(base, "idealis", "wazero")
		} else {
			dir = "off"
		}
	}
	caches.Lock()
	defer caches.Unlock()
	if cache, ok := caches.byDir[dir]; ok {
		return cache, nil
	}
	cache := idealis.NewCache()
	if dir != "off" {
		var err error
		if cache, err = idealis.NewCacheDir(dir); err != nil {
			return nil, fmt.Errorf("testkit: %s: %w", EnvWazeroCache, err)
		}
	}
	if caches.byDir == nil {
		caches.byDir = map[string]*idealis.Cache{}
	}
	caches.byDir[dir] = cache
	return cache, nil
}

// LoadCore resolves and instantiates the core Wasm, sharing compiled code through
// CompilationCache. Each call still returns a separate single-operation Core.
func LoadCore(ctx context.Context, explicit string) (*idealis.Core, error) {
	path, err := FindCoreWasm(explicit)
	if err != nil {
		return nil, err
	}
	wasm, err := os.ReadFile(path)
	if err != nil {
		return nil, err
	}
	cache, err := CompilationCache()
	if err != nil {
		return nil, err
	}
	core, err := idealis.NewWithOptions(ctx, wasm, idealis.Options{Cache: cache})
	if err != nil {
		return nil, fmt.Errorf("testkit: %s: %w", path, err)
	}
	return core, nil
}

// Core loads the core for a test and closes it on cleanup. The test is skipped only
// when nothing is configured and no checkout build exists (ErrNotFound).
func Core(t testing.TB, explicit string) *idealis.Core {
	t.Helper()
	core, err := LoadCore(context.Background(), explicit)
	if errors.Is(err, ErrNotFound) {
		t.Skipf("%v (run `just portable-build` in idealis)", err)
	}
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
