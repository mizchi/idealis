package testkit

import (
	"context"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"testing"

	idealis "github.com/mizchi/idealis/adapters/go"
)

// Environment variables shared with the other idealis harnesses.
const (
	EnvCoreWasm = "IDEALIS_CORE_WASM"
	EnvCLI      = "IDEALIS_CLI"
	EnvSeeds    = "PROPERTY_SEEDS"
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

// LoadCore resolves and instantiates the core Wasm.
func LoadCore(ctx context.Context, explicit string) (*idealis.Core, error) {
	path, err := FindCoreWasm(explicit)
	if err != nil {
		return nil, err
	}
	wasm, err := os.ReadFile(path)
	if err != nil {
		return nil, err
	}
	core, err := idealis.New(ctx, wasm)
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
