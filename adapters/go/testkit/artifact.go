package testkit

import (
	"encoding/json"
	"os"
	"path/filepath"
	"testing"
)

// ReadArtifact reads <dir>/<name>.json, a compiled finite model.
func ReadArtifact(dir, name string) ([]byte, error) {
	return os.ReadFile(filepath.Join(dir, name+".json"))
}

// ReadFixture decodes <dir>/<name>.fixture.json into v.
func ReadFixture(dir, name string, v any) error {
	bytes, err := os.ReadFile(filepath.Join(dir, name+".fixture.json"))
	if err != nil {
		return err
	}
	return json.Unmarshal(bytes, v)
}

// Artifact is ReadArtifact that fails the test.
func Artifact(t testing.TB, dir, name string) []byte {
	t.Helper()
	bytes, err := ReadArtifact(dir, name)
	if err != nil {
		t.Fatalf("artifact %s: %v", name, err)
	}
	return bytes
}

// Fixture is ReadFixture that fails the test.
func Fixture(t testing.TB, dir, name string, v any) {
	t.Helper()
	if err := ReadFixture(dir, name, v); err != nil {
		t.Fatalf("fixture %s: %v", name, err)
	}
}
