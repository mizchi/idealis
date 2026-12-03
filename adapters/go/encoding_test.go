package idealis_test

import (
	"context"
	"encoding/json"
	"os"
	"testing"

	idealis "github.com/mizchi/idealis/adapters/go"
)

// Shared fixtures from scripts/finite-model-fixtures.ts: the expanded v1 and
// compact v2 encodings must load in the Wasm core to the same verdicts.
func TestExpandedAndCompactArtifactsGiveTheSameVerdicts(t *testing.T) {
	read := func(name string) []byte {
		bytes, err := os.ReadFile("../../fixtures/finite-model/" + name)
		if err != nil {
			t.Fatal(err)
		}
		return bytes
	}
	var cases struct {
		Models []struct {
			Name      string `json:"name"`
			Expanded  string `json:"expanded"`
			Compact   string `json:"compact"`
			Histories []struct {
				Trace  idealis.Trace `json:"trace"`
				Status string        `json:"status"`
			} `json:"histories"`
		} `json:"models"`
	}
	if err := json.Unmarshal(read("cases.json"), &cases); err != nil {
		t.Fatal(err)
	}
	if len(cases.Models) < 2 {
		t.Fatalf("expected at least two fixture models, got %d", len(cases.Models))
	}
	core := loadCore(t)
	ctx := context.Background()
	for _, model := range cases.Models {
		traces := make([]idealis.Trace, len(model.Histories))
		for i, history := range model.Histories {
			traces[i] = history.Trace
		}
		var results [][]idealis.Result
		for _, file := range []string{model.Expanded, model.Compact} {
			artifact := json.RawMessage(read(file))
			direct, err := core.CheckHistories(ctx, artifact, traces)
			if err != nil {
				t.Fatalf("%s: %v", file, err)
			}
			handle, err := core.LoadModel(ctx, artifact)
			if err != nil {
				t.Fatalf("%s: %v", file, err)
			}
			loaded, err := handle.CheckHistories(ctx, traces)
			if err != nil {
				t.Fatalf("%s: %v", file, err)
			}
			if err := handle.Close(ctx); err != nil {
				t.Fatal(err)
			}
			assertJSONEqual(t, loaded, direct)
			for i, result := range loaded {
				if result.Status != model.Histories[i].Status {
					t.Fatalf("%s history %d: %s, want %s", file, i, result.Status, model.Histories[i].Status)
				}
			}
			results = append(results, loaded)
		}
		assertJSONEqual(t, results[1], results[0])
	}
	if _, err := core.LoadModel(ctx, json.RawMessage(`{"format":"modelt.finite-model","version":2,"name":"x","values":[],"labels":[],"initial":[[0,0]],"states":[]}`)); err == nil {
		t.Fatal("compact artifact with a dangling index was accepted")
	}
}
