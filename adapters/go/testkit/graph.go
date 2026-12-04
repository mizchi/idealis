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

// Graph is the transition graph of a modelt.finite-model v1 artifact, in artifact order.
// It is used only to choose action sequences; the core decides every verdict.
type Graph struct {
	Name       string
	Initial    []string
	States     []string
	Edges      map[string][]Edge
	Violations map[string][]string // state key → invariant labels baked into the artifact
}

// ParseGraph reads the parts of a finite artifact needed to generate paths.
func ParseGraph(artifact []byte) (*Graph, error) {
	var model struct {
		Format  string `json:"format"`
		Version int    `json:"version"`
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
	if model.Format != "modelt.finite-model" || model.Version != 1 {
		return nil, fmt.Errorf("testkit: unsupported artifact %q v%d", model.Format, model.Version)
	}
	graph := &Graph{Name: model.Name, Edges: map[string][]Edge{}, Violations: map[string][]string{}}
	for _, initial := range model.Initial {
		graph.Initial = append(graph.Initial, initial.Key)
	}
	for _, state := range model.States {
		graph.States = append(graph.States, state.Key)
		if len(state.Violations) > 0 {
			graph.Violations[state.Key] = state.Violations
		}
		edges := make([]Edge, 0, len(state.Transitions))
		for _, transition := range state.Transitions {
			edges = append(edges, Edge{Action: transition.Action, Target: transition.Target})
		}
		graph.Edges[state.Key] = edges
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
