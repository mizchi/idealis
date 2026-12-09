package testkit

import (
	"encoding/json"
	"fmt"
	"math/rand/v2"
	"strings"

	idealis "github.com/mizchi/idealis/adapters/go"
)

// Edge is one transition of a finite artifact.
type Edge struct {
	Action idealis.Value
	Target string
}

// Graph is the transition graph of a modelt.finite-model artifact, in artifact order.
// It is used only to choose action sequences; the core decides every verdict.
type Graph struct {
	Name       string
	Initial    []string
	States     []string
	Edges      map[string][]Edge
	Violations map[string][]string // state key → invariant labels baked into the artifact
}

// ParseGraph reads the parts of a finite artifact needed to generate paths.
// It accepts the expanded (version 1) and compact (version 2) encodings, which
// give the same graph, as the core's loader does.
func ParseGraph(artifact []byte) (*Graph, error) {
	var header struct {
		Format  string `json:"format"`
		Version int    `json:"version"`
	}
	if err := json.Unmarshal(artifact, &header); err != nil {
		return nil, err
	}
	if header.Format != "modelt.finite-model" || (header.Version != 1 && header.Version != 2) {
		return nil, fmt.Errorf("testkit: unsupported artifact %q v%d", header.Format, header.Version)
	}
	if header.Version == 2 {
		return parseCompact(artifact)
	}
	var model struct {
		Name    string `json:"name"`
		Initial []struct {
			Key string `json:"key"`
		} `json:"initial"`
		States []struct {
			Key         string   `json:"key"`
			Violations  []string `json:"violations"`
			Transitions []struct {
				Action idealis.Value `json:"action"`
				Target string        `json:"target"`
			} `json:"transitions"`
		} `json:"states"`
	}
	if err := json.Unmarshal(artifact, &model); err != nil {
		return nil, err
	}
	graph := newGraph(model.Name)
	for _, initial := range model.Initial {
		graph.Initial = append(graph.Initial, initial.Key)
	}
	for _, state := range model.States {
		edges := make([]Edge, 0, len(state.Transitions))
		for _, transition := range state.Transitions {
			edges = append(edges, Edge{Action: transition.Action, Target: transition.Target})
		}
		if err := graph.addState(state.Key, state.Violations, edges); err != nil {
			return nil, err
		}
	}
	return graph, nil
}

func newGraph(name string) *Graph {
	return &Graph{Name: name, Edges: map[string][]Edge{}, Violations: map[string][]string{}}
}

func (graph *Graph) addState(key string, violations []string, edges []Edge) error {
	if _, seen := graph.Edges[key]; seen {
		return fmt.Errorf("testkit: duplicate state key %q", key)
	}
	graph.States = append(graph.States, key)
	if len(violations) > 0 {
		graph.Violations[key] = violations
	}
	graph.Edges[key] = edges
	return nil
}

// indexes reads a tuple of indexes; JSON null is rejected, not read as 0.
func indexes(tuple []*int, length int) ([]int, bool) {
	if len(tuple) != length {
		return nil, false
	}
	out := make([]int, length)
	for position, index := range tuple {
		if index == nil {
			return nil, false
		}
		out[position] = *index
	}
	return out, true
}

// parseCompact expands the version 2 encoding: actions and observations are
// indexes into values, violations into labels, and states are referred to by
// their position in states.
func parseCompact(artifact []byte) (*Graph, error) {
	var model struct {
		Name    *string              `json:"name"`
		Values  *[]idealis.Value     `json:"values"`
		Labels  *[]string            `json:"labels"`
		Initial *[][]*int            `json:"initial"`
		States  *[][]json.RawMessage `json:"states"`
	}
	if err := json.Unmarshal(artifact, &model); err != nil {
		return nil, err
	}
	if model.Name == nil || model.Values == nil || model.Labels == nil || model.Initial == nil || model.States == nil {
		return nil, fmt.Errorf("testkit: compact artifact needs name, values, labels, initial and states")
	}
	values, labels := *model.Values, *model.Labels
	type state struct {
		key         string
		violations  []*int
		transitions [][]*int
	}
	states := make([]state, 0, len(*model.States))
	for _, raw := range *model.States {
		if len(raw) != 3 {
			return nil, fmt.Errorf("testkit: compact state needs [key, violations, transitions]")
		}
		var parsed state
		for index, target := range []any{&parsed.key, &parsed.violations, &parsed.transitions} {
			if err := json.Unmarshal(raw[index], target); err != nil {
				return nil, err
			}
		}
		states = append(states, parsed)
	}
	inRange := func(index, length int) bool { return index >= 0 && index < length }
	graph := newGraph(*model.Name)
	for _, tuple := range *model.Initial {
		initial, ok := indexes(tuple, 2)
		if !ok || !inRange(initial[0], len(states)) || !inRange(initial[1], len(values)) {
			return nil, fmt.Errorf("testkit: invalid compact initial %v", initial)
		}
		graph.Initial = append(graph.Initial, states[initial[0]].key)
	}
	for _, current := range states {
		violations := make([]string, 0, len(current.violations))
		for _, label := range current.violations {
			if label == nil || !inRange(*label, len(labels)) {
				return nil, fmt.Errorf("testkit: invalid compact label in state %q", current.key)
			}
			violations = append(violations, labels[*label])
		}
		edges := make([]Edge, 0, len(current.transitions))
		for _, tuple := range current.transitions {
			edge, ok := indexes(tuple, 3)
			if !ok || !inRange(edge[0], len(values)) || !inRange(edge[1], len(states)) || !inRange(edge[2], len(values)) {
				return nil, fmt.Errorf("testkit: invalid compact edge %v", edge)
			}
			edges = append(edges, Edge{Action: values[edge[0]], Target: states[edge[1]].key})
		}
		if err := graph.addState(current.key, violations, edges); err != nil {
			return nil, err
		}
	}
	return graph, nil
}

// EdgeCoverPaths returns one action sequence per reachable transition s -a-> t:
// the shortest action prefix from an initial state to s, followed by a.
// With nondeterministic transitions the prefix may land elsewhere at run time;
// the core then reports that path as invalid rather than matched.
func (graph *Graph) EdgeCoverPaths() [][]idealis.Value {
	prefix := map[string][]idealis.Value{}
	var queue []string
	for _, key := range graph.Initial {
		if _, seen := prefix[key]; !seen {
			prefix[key] = []idealis.Value{}
			queue = append(queue, key)
		}
	}
	for len(queue) > 0 {
		key := queue[0]
		queue = queue[1:]
		for _, edge := range graph.Edges[key] {
			if _, seen := prefix[edge.Target]; seen {
				continue
			}
			prefix[edge.Target] = appendAction(prefix[key], edge.Action)
			queue = append(queue, edge.Target)
		}
	}
	var paths [][]idealis.Value
	for _, key := range graph.States {
		start, reachable := prefix[key]
		if !reachable {
			continue
		}
		for _, edge := range graph.Edges[key] {
			paths = append(paths, appendAction(start, edge.Action))
		}
	}
	return paths
}

func appendAction(prefix []idealis.Value, action idealis.Value) []idealis.Value {
	return append(append(make([]idealis.Value, 0, len(prefix)+1), prefix...), action)
}

// WalkOptions configures seeded random walks over the artifact graph.
type WalkOptions struct {
	Seed      uint32
	Cases     int
	MinLength int
	MaxLength int // values below MinLength are raised to MinLength
}

// RandomWalks returns Cases seeded walks. Each step picks a distinct enabled action
// uniformly, then one of its targets uniformly, so nondeterministic actions are not
// over-weighted. A walk stops early at a state without transitions.
func (graph *Graph) RandomWalks(options WalkOptions) [][]idealis.Value {
	random := rand.New(rand.NewPCG(uint64(options.Seed), 0x5eed))
	maximum := max(options.MaxLength, options.MinLength)
	walks := make([][]idealis.Value, 0, max(options.Cases, 0))
	for range options.Cases {
		length := options.MinLength + random.IntN(maximum-options.MinLength+1)
		walk := make([]idealis.Value, 0, length)
		if len(graph.Initial) == 0 {
			walks = append(walks, walk)
			continue
		}
		key := graph.Initial[random.IntN(len(graph.Initial))]
		for range length {
			actions, targets := graph.grouped(key)
			if len(actions) == 0 {
				break
			}
			chosen := random.IntN(len(actions))
			walk = append(walk, actions[chosen])
			choices := targets[string(actions[chosen])]
			key = choices[random.IntN(len(choices))]
		}
		walks = append(walks, walk)
	}
	return walks
}

func (graph *Graph) grouped(key string) ([]idealis.Value, map[string][]string) {
	var actions []idealis.Value
	targets := map[string][]string{}
	for _, edge := range graph.Edges[key] {
		name := string(edge.Action)
		if _, seen := targets[name]; !seen {
			actions = append(actions, edge.Action)
		}
		targets[name] = append(targets[name], edge.Target)
	}
	return actions, targets
}

// StringOf decodes a portable string value.
func StringOf(value idealis.Value) (string, error) {
	var tagged struct {
		Type  string `json:"type"`
		Value string `json:"value"`
	}
	if err := json.Unmarshal(value, &tagged); err != nil {
		return "", err
	}
	if tagged.Type != "string" {
		return "", fmt.Errorf("testkit: expected a string value, got %s", value)
	}
	return tagged.Value, nil
}

// Describe renders actions for people: strings bare, other values as portable JSON.
func Describe(actions []idealis.Value) string {
	parts := make([]string, 0, len(actions))
	for _, action := range actions {
		if text, err := StringOf(action); err == nil {
			parts = append(parts, text)
		} else {
			parts = append(parts, string(action))
		}
	}
	return strings.Join(parts, " → ")
}
