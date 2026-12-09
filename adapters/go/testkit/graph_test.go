package testkit_test

import (
	"os"
	"reflect"
	"testing"

	"github.com/mizchi/idealis/adapters/go/testkit"
)

func graph(t *testing.T, name string) *testkit.Graph {
	t.Helper()
	g, err := testkit.ParseGraph(testkit.Artifact(t, specs, name))
	if err != nil {
		t.Fatal(err)
	}
	return g
}

func TestEdgeCoverPathsVisitEveryReachableTransition(t *testing.T) {
	g := graph(t, "counter")
	if g.Name != "bounded-counter" {
		t.Fatalf("name %q", g.Name)
	}
	var got []string
	for _, path := range g.EdgeCoverPaths() {
		got = append(got, testkit.Describe(path))
	}
	want := []string{
		"inc", "read",
		"inc → inc", "inc → dec", "inc → read",
		"inc → inc → inc", "inc → inc → dec", "inc → inc → read",
		"inc → inc → inc → dec", "inc → inc → inc → read",
	}
	if !reflect.DeepEqual(got, want) {
		t.Fatalf("paths\n got %q\nwant %q", got, want)
	}
}

func TestEdgeCoverSkipsUnreachableStates(t *testing.T) {
	var got []string
	for _, path := range graph(t, "coin").EdgeCoverPaths() {
		got = append(got, testkit.Describe(path))
	}
	want := []string{"flip", "flip", "flip → take-h", "flip → take-t"}
	if !reflect.DeepEqual(got, want) {
		t.Fatalf("got %q, want %q", got, want)
	}
}

func TestEmptyModelHasNoPaths(t *testing.T) {
	if paths := graph(t, "idle").EdgeCoverPaths(); len(paths) != 0 {
		t.Fatalf("idle paths %v", paths)
	}
}

func TestParseGraphRejectsOtherFormats(t *testing.T) {
	for _, input := range []string{`{"format":"modelt.portable-trace","version":1}`, `{"format":"modelt.finite-model","version":2}`, `[`} {
		if _, err := testkit.ParseGraph([]byte(input)); err == nil {
			t.Fatalf("accepted %s", input)
		}
	}
}

func TestViolations(t *testing.T) {
	g, err := testkit.ParseGraph([]byte(`{"format":"modelt.finite-model","version":1,"name":"v","initial":[{"key":"a"}],"states":[{"key":"a","violations":["bad"],"transitions":[]},{"key":"b","violations":[],"transitions":[]}]}`))
	if err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(g.Violations, map[string][]string{"a": {"bad"}}) {
		t.Fatalf("violations %v", g.Violations)
	}
}

func TestRandomWalksAreSeededAndFollowEdges(t *testing.T) {
	g := graph(t, "counter")
	options := testkit.WalkOptions{Seed: 7, Cases: 20, MinLength: 2, MaxLength: 6}
	first, second := g.RandomWalks(options), g.RandomWalks(options)
	if !reflect.DeepEqual(first, second) {
		t.Fatal("same seed produced different walks")
	}
	options.Seed = 8
	if reflect.DeepEqual(first, g.RandomWalks(options)) {
		t.Fatal("different seeds produced the same walks")
	}
	for _, walk := range first {
		if len(walk) < 2 || len(walk) > 6 {
			t.Fatalf("length %d outside 2..6", len(walk))
		}
		level := 0
		for _, action := range walk {
			name, _ := testkit.StringOf(action)
			switch name {
			case "inc":
				level++
			case "dec":
				level--
			}
			if level < 0 || level > 3 {
				t.Fatalf("walk left the graph: %s", testkit.Describe(walk))
			}
		}
	}
}

func TestDescribe(t *testing.T) {
	if got := testkit.Describe(values(t, "inc", 3, true)); got != `inc → {"type":"int","value":"3"} → {"type":"bool","value":true}` {
		t.Fatalf("describe %s", got)
	}
}

// The compact (v2) encoding of a model gives the same graph as its expanded
// (v1) form, as the core's loader does (fixtures/finite-model).
func TestParseGraphReadsTheCompactEncoding(t *testing.T) {
	for _, name := range []string{"branching", "durable-counter"} {
		read := func(suffix string) *testkit.Graph {
			bytes, err := os.ReadFile("../../../fixtures/finite-model/" + name + suffix)
			if err != nil {
				t.Fatal(err)
			}
			g, err := testkit.ParseGraph(bytes)
			if err != nil {
				t.Fatalf("%s%s: %v", name, suffix, err)
			}
			return g
		}
		expanded, compact := read(".v1.json"), read(".compact.json")
		if !reflect.DeepEqual(expanded, compact) {
			t.Fatalf("%s: compact graph differs\nv1: %+v\nv2: %+v", name, expanded, compact)
		}
		if len(compact.EdgeCoverPaths()) == 0 {
			t.Fatalf("%s: no paths", name)
		}
	}
}

func TestParseGraphRejectsBrokenCompactIndexes(t *testing.T) {
	for _, input := range []string{
		`{"format":"modelt.finite-model","version":2,"name":"m","values":[],"labels":[],"initial":[[0,0]],"states":[["a",[],[]]]}`,
		`{"format":"modelt.finite-model","version":2,"name":"m","values":[{"type":"int","value":"0"}],"labels":[],"initial":[[1,0]],"states":[["a",[],[]]]}`,
		`{"format":"modelt.finite-model","version":2,"name":"m","values":[{"type":"int","value":"0"}],"labels":[],"initial":[[0,0]],"states":[["a",[3],[]]]}`,
		`{"format":"modelt.finite-model","version":2,"name":"m","values":[{"type":"int","value":"0"}],"labels":[],"initial":[[0,0]],"states":[["a",[],[[0,5,0]]]]}`,
		`{"format":"modelt.finite-model","version":2,"name":"m","values":[{"type":"int","value":"0"}],"labels":[],"initial":[[0,0]],"states":[["a",[],[[0,0]]]]}`,
		`{"format":"modelt.finite-model","version":3,"name":"m"}`,
		// JSON null is not index 0.
		`{"format":"modelt.finite-model","version":2,"name":"m","values":[{"type":"int","value":"0"}],"labels":[],"initial":[[0,0]],"states":[["a",[],[[null,0,0]]]]}`,
		`{"format":"modelt.finite-model","version":2,"name":"m","values":[{"type":"int","value":"0"}],"labels":[],"initial":[[null,0]],"states":[["a",[],[]]]}`,
		`{"format":"modelt.finite-model","version":2,"name":"m","values":[{"type":"int","value":"0"}],"labels":["x"],"initial":[[0,0]],"states":[["a",[null],[]]]}`,
		// A repeated state key would overwrite the first row's edges.
		`{"format":"modelt.finite-model","version":2,"name":"m","values":[{"type":"int","value":"0"}],"labels":[],"initial":[[0,0]],"states":[["a",[],[[0,1,0]]],["a",[],[]]]}`,
		`{"format":"modelt.finite-model","version":1,"name":"m","initial":[{"key":"a"}],"states":[{"key":"a","violations":[],"transitions":[]},{"key":"a","violations":[],"transitions":[]}]}`,
	} {
		if _, err := testkit.ParseGraph([]byte(input)); err == nil {
			t.Fatalf("accepted %s", input)
		}
	}
}
