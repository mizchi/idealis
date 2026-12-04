package testkit_test

import (
	"context"
	"os"
	"path/filepath"
	"testing"

	"github.com/mizchi/idealis/adapters/go/testkit"
)

func TestLoadCoreWritesTheConfiguredCacheDir(t *testing.T) {
	dir := filepath.Join(t.TempDir(), "wazero")
	t.Setenv(testkit.EnvWazeroCache, dir)
	core, err := testkit.LoadCore(context.Background(), repoWasm)
	if err != nil {
		t.Fatal(err)
	}
	if err := core.Close(context.Background()); err != nil {
		t.Fatal(err)
	}
	entries, err := os.ReadDir(dir)
	if err != nil || len(entries) == 0 {
		t.Fatalf("compiled core was not cached in %s: %v", dir, err)
	}
	// The cache is process-wide per setting, so later Cores reuse the compiled code.
	first, err := testkit.CompilationCache()
	if err != nil {
		t.Fatal(err)
	}
	second, err := testkit.CompilationCache()
	if err != nil || first != second {
		t.Fatalf("cache is not shared: %p %p %v", first, second, err)
	}
}

func TestCacheOffKeepsAProcessCache(t *testing.T) {
	t.Setenv(testkit.EnvWazeroCache, "off")
	off, err := testkit.CompilationCache()
	if err != nil || off == nil {
		t.Fatalf("off must still share compiled code in memory: %v", err)
	}
	t.Setenv(testkit.EnvWazeroCache, t.TempDir())
	dir, err := testkit.CompilationCache()
	if err != nil || dir == off {
		t.Fatalf("each setting needs its own cache: %p %p %v", off, dir, err)
	}
}
