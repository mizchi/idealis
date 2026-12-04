package testkit_test

import (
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
