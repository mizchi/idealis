package testkit_test

import (
	"context"
	"errors"
	"os"
	"path/filepath"
	"testing"

	"github.com/mizchi/idealis/adapters/go/testkit"
)

func TestFindPrefersExplicitThenEnv(t *testing.T) {
	dir := t.TempDir()
	explicit := filepath.Join(dir, "explicit.wasm")
	fromEnv := filepath.Join(dir, "env.wasm")
	for _, path := range []string{explicit, fromEnv} {
		if err := os.WriteFile(path, []byte{0}, 0o600); err != nil {
			t.Fatal(err)
		}
	}
	t.Setenv(testkit.EnvCoreWasm, fromEnv)
	if got, err := testkit.FindCoreWasm(explicit); err != nil || got != explicit {
		t.Fatalf("explicit: %q %v", got, err)
	}
	if got, err := testkit.FindCoreWasm(""); err != nil || got != fromEnv {
		t.Fatalf("env: %q %v", got, err)
	}
}

func TestFindConfiguredButMissingIsAnError(t *testing.T) {
	missing := filepath.Join(t.TempDir(), "missing.wasm")
	if _, err := testkit.FindCoreWasm(missing); err == nil || errors.Is(err, testkit.ErrNotFound) {
		t.Fatalf("explicit missing path must fail, not skip: %v", err)
	}
	t.Setenv(testkit.EnvCLI, missing)
	if _, err := testkit.FindCLI(""); err == nil || errors.Is(err, testkit.ErrNotFound) {
		t.Fatalf("configured missing env path must fail, not skip: %v", err)
	}
}

func TestFindSearchesParentsOfWorkingDirectory(t *testing.T) {
	t.Setenv(testkit.EnvCoreWasm, "")
	got, err := testkit.FindCoreWasm("")
	if err != nil {
		t.Fatal(err)
	}
	want, _ := filepath.Abs(repoWasm)
	if got != want {
		t.Fatalf("got %q, want %q", got, want)
	}
	t.Chdir(t.TempDir())
	if _, err := testkit.FindCoreWasm(""); !errors.Is(err, testkit.ErrNotFound) {
		t.Fatalf("outside a checkout: %v", err)
	}
}

func TestLoadCoreRejectsInvalidWasm(t *testing.T) {
	path := filepath.Join(t.TempDir(), "bad.wasm")
	if err := os.WriteFile(path, []byte("not wasm"), 0o600); err != nil {
		t.Fatal(err)
	}
	if _, err := testkit.LoadCore(context.Background(), path); err == nil {
		t.Fatal("invalid Wasm loaded")
	}
}

func TestArtifactAndFixture(t *testing.T) {
	dir := t.TempDir()
	if err := os.WriteFile(filepath.Join(dir, "m.json"), []byte(`{"format":"modelt.finite-model"}`), 0o600); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(dir, "m.fixture.json"), []byte(`{"limit":3}`), 0o600); err != nil {
		t.Fatal(err)
	}
	if got := string(testkit.Artifact(t, dir, "m")); got != `{"format":"modelt.finite-model"}` {
		t.Fatalf("artifact %s", got)
	}
	var fixture struct{ Limit int }
	testkit.Fixture(t, dir, "m", &fixture)
	if fixture.Limit != 3 {
		t.Fatalf("fixture %+v", fixture)
	}
	if _, err := testkit.ReadArtifact(dir, "absent"); err == nil {
		t.Fatal("absent artifact read")
	}
	if err := testkit.ReadFixture(dir, "absent", &fixture); err == nil {
		t.Fatal("absent fixture read")
	}
}

func TestSeeds(t *testing.T) {
	t.Setenv(testkit.EnvSeeds, "")
	seeds, err := testkit.ParseSeeds(3)
	if err != nil || len(seeds) != 3 {
		t.Fatalf("%v %v", seeds, err)
	}
	for _, seed := range seeds {
		if seed == 0 {
			t.Fatal("zero seed is rejected by idealis-cli")
		}
	}
	again, _ := testkit.ParseSeeds(3)
	if seeds[0] != again[0] || seeds[2] != again[2] {
		t.Fatal("seeds are not reproducible")
	}
	t.Setenv(testkit.EnvSeeds, "5")
	if seeds, err := testkit.ParseSeeds(3); err != nil || len(seeds) != 5 {
		t.Fatalf("override: %v %v", seeds, err)
	}
	for _, bad := range []string{"0", "-1", "x"} {
		t.Setenv(testkit.EnvSeeds, bad)
		if _, err := testkit.ParseSeeds(3); err == nil {
			t.Fatalf("accepted %s=%q", testkit.EnvSeeds, bad)
		}
	}
}

func TestCoreSkipsOnlyWhenNothingIsFound(t *testing.T) {
	t.Setenv(testkit.EnvCoreWasm, "")
	t.Chdir(t.TempDir())
	reached := false
	t.Run("unconfigured", func(t *testing.T) {
		testkit.Core(t, "")
		reached = true
	})
	if reached {
		t.Fatal("Core returned without a Wasm")
	}
}
