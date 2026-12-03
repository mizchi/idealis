package testkit

import (
	"bufio"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os"
	"os/exec"
	"sync"
	"testing"

	idealis "github.com/mizchi/idealis/adapters/go"
)

// idealis-cli (idealis-connect) owns generation and shrinking, so Go runs use the same
// seeds and shrink order as the TS and Rust hosts. Go only executes the proposed
// action sequences with fresh Drivers and returns the core's verdicts.

// Case is an idealis.test-case v1, usable for saving and replaying counterexamples.
type Case struct {
	Format           string            `json:"format"`
	Version          uint32            `json:"version"`
	Rng              string            `json:"rng"`
	GeneratorID      string            `json:"generatorId"`
	GeneratorVersion string            `json:"generatorVersion"`
	Seed             uint32            `json:"seed"`
	Index            uint32            `json:"index"`
	Actions          []json.RawMessage `json:"actions"`
}

// Values returns the actions for Suite.Check.
func (c *Case) Values() []idealis.Value {
	values := make([]idealis.Value, len(c.Actions))
	for i, action := range c.Actions {
		values[i] = idealis.Value(action)
	}
	return values
}

// ShrinkSummary reports whether shrinking reached a minimal case within budget.
type ShrinkSummary struct {
	Status string `json:"status"`
	Checks uint32 `json:"checks"`
}

// PropertyResult is the part of idealis-connect's TestResult a Go caller needs.
// Status is passed, failed, exhausted, inconclusive, error or not-failing.
type PropertyResult struct {
	Status         string         `json:"status"`
	Reason         string         `json:"reason"`
	Seed           uint32         `json:"seed"`
	Attempts       uint32         `json:"attempts"`
	Cases          uint32         `json:"cases"`
	Skips          uint32         `json:"skips"`
	Shrink         *ShrinkSummary `json:"shrink"`
	Counterexample *Case          `json:"counterexample"`
	Signature      string         `json:"signature"`
}

// PropertyOptions is the budget of one session (one seed). idealis-connect accepts
// at most 256 cases, 4096 attempts, 2..512 shrink checks and 128 actions per case.
type PropertyOptions struct {
	Seed            uint32 // non-zero
	Cases           uint32 // 0 means 64
	MinLength       int
	MaxLength       int
	MaxShrinkChecks uint32 // 0 means 256
	// Signature identifies "the same failure"; shrinking keeps only candidates with
	// the same signature. nil means DefaultSignature.
	Signature func(idealis.Result) string
	// Allow restricts the transitions used for generation and shrinking (nil keeps all),
	// e.g. to exclude an action with a known divergence.
	Allow func(action idealis.Value) bool
}

const propertyWork = 50_000_000

// DefaultSignature is the action at the failing step, or "reset".
func DefaultSignature(result idealis.Result) string {
	if n := len(result.Trace.Steps); n > 0 {
		return Describe([]idealis.Value{result.Trace.Steps[n-1].Action})
	}
	return "reset"
}

// CLI is a running idealis-cli process. It serves one session at a time.
type CLI struct {
	mu     sync.Mutex
	cmd    *exec.Cmd
	input  io.WriteCloser
	output *bufio.Scanner
}

// StartCLI starts idealis-cli at path. Close stops it.
func StartCLI(path string) (*CLI, error) {
	cmd := exec.Command(path)
	input, err := cmd.StdinPipe()
	if err != nil {
		return nil, err
	}
	stdout, err := cmd.StdoutPipe()
	if err != nil {
		return nil, err
	}
	cmd.Stderr = os.Stderr
	if err := cmd.Start(); err != nil {
		return nil, err
	}
	output := bufio.NewScanner(stdout)
	output.Buffer(make([]byte, 1<<20), 64<<20)
	return &CLI{cmd: cmd, input: input, output: output}, nil
}

// Close ends the process by closing its input.
func (cli *CLI) Close() error {
	cli.mu.Lock()
	defer cli.mu.Unlock()
	return errors.Join(cli.input.Close(), cli.cmd.Wait())
}

// RequireCLI resolves (FindCLI) and starts idealis-cli for a test, stopping it on
// cleanup. The test is skipped only when nothing is configured or built.
func RequireCLI(t testing.TB, explicit string) *CLI {
	t.Helper()
	path, err := FindCLI(explicit)
	if errors.Is(err, ErrNotFound) {
		t.Skipf("%v (run `cargo build --release --manifest-path crates/idealis-cli/Cargo.toml` in idealis)", err)
	}
	if err != nil {
		t.Fatal(err)
	}
	cli, err := StartCLI(path)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() {
		if err := cli.Close(); err != nil {
			t.Error(err)
		}
	})
	return cli
}

type generator struct {
	ID        string                `json:"id"`
	Version   string                `json:"version"`
	Initial   []string              `json:"initial"`
	States    map[string][]wireEdge `json:"states"`
	MinLength int                   `json:"minLength"`
	MaxLength int                   `json:"maxLength"`
}

type wireEdge struct {
	Action idealis.Value `json:"action"`
	Target string        `json:"target"`
}

func generatorOf(graph *Graph, minLength, maxLength int, allow func(idealis.Value) bool) generator {
	result := generator{ID: "artifact", Version: "1", Initial: graph.Initial, States: map[string][]wireEdge{}, MinLength: minLength, MaxLength: maxLength}
	if result.Initial == nil {
		result.Initial = []string{}
	}
	for _, key := range graph.States {
		edges := []wireEdge{}
		for _, edge := range graph.Edges[key] {
			if allow == nil || allow(edge.Action) {
				edges = append(edges, wireEdge{Action: edge.Action, Target: edge.Target})
			}
		}
		result.States[key] = edges
	}
	return result
}

type verdict struct {
	Status    string `json:"status"`
	Signature string `json:"signature,omitempty"`
	Message   string `json:"message,omitempty"`
}

type reply struct {
	Kind   string          `json:"kind"`
	Error  json.RawMessage `json:"error"`
	Effect struct {
		Kind   string         `json:"kind"`
		ID     uint32         `json:"id"`
		Case   Case           `json:"case"`
		Result PropertyResult `json:"result"`
	} `json:"effect"`
}

func (cli *CLI) call(request any) (reply, error) {
	bytes, err := json.Marshal(map[string]any{"version": 1, "request": request})
	if err != nil {
		return reply{}, err
	}
	if _, err := cli.input.Write(append(bytes, '\n')); err != nil {
		return reply{}, err
	}
	if !cli.output.Scan() {
		return reply{}, fmt.Errorf("testkit: idealis-cli closed: %v", cli.output.Err())
	}
	var response reply
	if err := json.Unmarshal(cli.output.Bytes(), &response); err != nil {
		return reply{}, err
	}
	if response.Kind != "effect" {
		return reply{}, fmt.Errorf("testkit: idealis-cli: %s", cli.output.Text())
	}
	return response, nil
}

// drive answers evaluate effects until the session is done.
func (cli *CLI) drive(ctx context.Context, suite *Suite, newDriver func() idealis.Driver, signature func(idealis.Result) string, response reply) (PropertyResult, error) {
	for response.Effect.Kind != "done" {
		if err := ctx.Err(); err != nil {
			_, _ = cli.call(map[string]any{"kind": "cancel"})
			return PropertyResult{}, err
		}
		next := map[string]any{"kind": "resume", "id": response.Effect.ID, "verdict": evaluate(ctx, suite, newDriver, response.Effect.Case.Values(), signature)}
		var err error
		if response, err = cli.call(next); err != nil {
			return PropertyResult{}, err
		}
	}
	return response.Effect.Result, nil
}

func evaluate(ctx context.Context, suite *Suite, newDriver func() idealis.Driver, actions []idealis.Value, signature func(idealis.Result) string) verdict {
	result, err := suite.Check(ctx, newDriver(), actions)
	if err != nil {
		return verdict{Status: "error", Message: err.Error()}
	}
	switch result.Status {
	case "matched":
		return verdict{Status: "matched"}
	case "mismatch":
		return verdict{Status: "mismatch", Signature: signature(result)}
	default:
		return verdict{Status: "invalid"}
	}
}

// Property generates random action sequences over the artifact graph, runs each with
// a fresh Driver and, on a mismatch, returns the shrunk counterexample. When
// MinLength > 0 the counterexample is shrunk again without that lower bound.
func (cli *CLI) Property(ctx context.Context, suite *Suite, newDriver func() idealis.Driver, options PropertyOptions) (PropertyResult, error) {
	cli.mu.Lock()
	defer cli.mu.Unlock()
	if options.Signature == nil {
		options.Signature = DefaultSignature
	}
	if options.Cases == 0 {
		options.Cases = 64
	}
	if options.MaxShrinkChecks == 0 {
		options.MaxShrinkChecks = 256
	}
	plan := generatorOf(suite.Graph, options.MinLength, options.MaxLength, options.Allow)
	response, err := cli.call(map[string]any{"kind": "property", "plan": map[string]any{
		"generator": plan, "seed": options.Seed, "cases": options.Cases, "maxAttempts": min(options.Cases*4, 4096),
		"maxShrinkChecks": options.MaxShrinkChecks, "maxWork": propertyWork,
	}})
	if err != nil {
		return PropertyResult{}, err
	}
	result, err := cli.drive(ctx, suite, newDriver, options.Signature, response)
	if err != nil || result.Status != "failed" || result.Counterexample == nil || options.MinLength == 0 {
		return result, err
	}
	// The generation minimum also bounds shrinking; shrink again on the same graph without it.
	plan.MinLength = 0
	response, err = cli.call(map[string]any{"kind": "shrink", "generator": plan, "case": result.Counterexample, "maxChecks": options.MaxShrinkChecks, "maxWork": propertyWork})
	if err != nil {
		return PropertyResult{}, err
	}
	shrunk, err := cli.drive(ctx, suite, newDriver, options.Signature, response)
	if err != nil {
		return PropertyResult{}, err
	}
	if shrunk.Counterexample != nil {
		result.Counterexample, result.Shrink, result.Signature = shrunk.Counterexample, shrunk.Shrink, shrunk.Signature
	}
	return result, nil
}

// FormatCounterexample renders a shrunk counterexample, or "" when there is none.
func FormatCounterexample(result PropertyResult) string {
	if result.Counterexample == nil {
		return ""
	}
	shrink := "none"
	if result.Shrink != nil {
		shrink = result.Shrink.Status
	}
	return fmt.Sprintf("counterexample (seed=%d index=%d shrink=%s, %d actions, signature=%q):\n  %s",
		result.Counterexample.Seed, result.Counterexample.Index, shrink, len(result.Counterexample.Actions), result.Signature,
		Describe(result.Counterexample.Values()))
}
