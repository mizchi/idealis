package testkit

import (
	"context"
	"errors"
	"fmt"
	"strings"
	"testing"

	idealis "github.com/mizchi/idealis/adapters/go"
)

// Suite binds one artifact, its graph and a loaded model handle on a Core.
// Like the Core, a Suite runs one check at a time.
type Suite struct {
	Artifact []byte
	Graph    *Graph
	Model    *idealis.ModelHandle
}

// Open parses the artifact and indexes it once in the core.
func Open(ctx context.Context, core *idealis.Core, artifact []byte) (*Suite, error) {
	graph, err := ParseGraph(artifact)
	if err != nil {
		return nil, err
	}
	model, err := core.LoadModel(ctx, artifact)
	if err != nil {
		return nil, err
	}
	return &Suite{Artifact: artifact, Graph: graph, Model: model}, nil
}

// Close releases the model handle.
func (suite *Suite) Close(ctx context.Context) error { return suite.Model.Close(ctx) }

// NewSuite is Open that fails the test and closes the handle on cleanup.
func NewSuite(t testing.TB, core *idealis.Core, artifact []byte) *Suite {
	t.Helper()
	suite, err := Open(context.Background(), core, artifact)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() {
		if err := suite.Close(context.Background()); err != nil {
			t.Error(err)
		}
	})
	return suite
}

// Check runs one action sequence against driver.
func (suite *Suite) Check(ctx context.Context, driver idealis.Driver, actions []idealis.Value) (idealis.Result, error) {
	return suite.Model.Check(ctx, driver, actions)
}

// Report summarizes runs. Invalid results are paths the model could not follow
// with the observed behavior (an action impossible in every candidate state);
// they are neither matched nor mismatched.
type Report struct {
	Checked    int
	Mismatches []idealis.Result
	Invalid    []idealis.Result
}

// Matched counts paths the core accepted.
func (report Report) Matched() int {
	return report.Checked - len(report.Mismatches) - len(report.Invalid)
}

// CheckPaths runs each path with a fresh Driver from newDriver. With stopAfter > 0
// it stops after that many mismatches. Driver and core errors abort the run.
func (suite *Suite) CheckPaths(ctx context.Context, newDriver func() idealis.Driver, paths [][]idealis.Value, stopAfter int) (Report, error) {
	var report Report
	for _, path := range paths {
		result, err := suite.Check(ctx, newDriver(), path)
		if err != nil {
			return report, fmt.Errorf("testkit: path [%s]: %w", Describe(path), err)
		}
		report.Checked++
		switch result.Status {
		case "matched":
		case "mismatch":
			report.Mismatches = append(report.Mismatches, result)
			if stopAfter > 0 && len(report.Mismatches) >= stopAfter {
				return report, nil
			}
		case "invalid":
			report.Invalid = append(report.Invalid, result)
		default:
			return report, fmt.Errorf("testkit: path [%s]: unknown status %q", Describe(path), result.Status)
		}
	}
	return report, nil
}

// CheckEdges runs the edge-cover paths of the artifact.
func (suite *Suite) CheckEdges(ctx context.Context, newDriver func() idealis.Driver, stopAfter int) (Report, error) {
	return suite.CheckPaths(ctx, newDriver, suite.Graph.EdgeCoverPaths(), stopAfter)
}

// RandomWalks runs seeded random walks of the artifact graph.
func (suite *Suite) RandomWalks(ctx context.Context, newDriver func() idealis.Driver, options WalkOptions) (Report, error) {
	if options.Cases < 1 {
		return Report{}, errors.New("testkit: RandomWalks needs at least one case")
	}
	return suite.CheckPaths(ctx, newDriver, suite.Graph.RandomWalks(options), 0)
}

// Actions returns the actions executed up to the result's last step.
func Actions(result idealis.Result) []idealis.Value {
	actions := make([]idealis.Value, 0, len(result.Trace.Steps))
	for _, step := range result.Trace.Steps {
		actions = append(actions, step.Action)
	}
	return actions
}

// FormatMismatch states which action sequence failed, and what was expected and observed.
func FormatMismatch(result idealis.Result) string {
	expected := make([]string, 0, len(result.Expected))
	for _, value := range result.Expected {
		expected = append(expected, string(value))
	}
	return fmt.Sprintf("%s at step %d: [%s]\n  expected %s\n  actual   %s",
		result.Status, result.CheckedSteps, Describe(Actions(result)), strings.Join(expected, " | "), result.Actual)
}

// RequireMatched fails the test for each mismatch, and when no path was established
// (nothing checked, or every path invalid). Invalid paths are logged as uncovered.
func RequireMatched(t testing.TB, report Report) {
	t.Helper()
	for _, result := range report.Mismatches {
		t.Errorf("%s", FormatMismatch(result))
	}
	for _, result := range report.Invalid {
		t.Logf("not covered: %s", FormatMismatch(result))
	}
	if report.Checked == len(report.Invalid) {
		t.Fatalf("no path was established: %d checked, %d invalid", report.Checked, len(report.Invalid))
		return
	}
	t.Logf("%d paths checked: %d matched, %d mismatched, %d invalid", report.Checked, report.Matched(), len(report.Mismatches), len(report.Invalid))
}
