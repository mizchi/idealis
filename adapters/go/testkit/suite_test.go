package testkit_test

import (
	"context"
	"strings"
	"testing"

	idealis "github.com/mizchi/idealis/adapters/go"
	"github.com/mizchi/idealis/adapters/go/testkit"
)

func TestCheckEdgesMatchesCorrectImplementation(t *testing.T) {
	s := suite(t, "counter")
	report, err := s.CheckEdges(context.Background(), counter(false), 0)
	if err != nil {
		t.Fatal(err)
	}
	if report.Checked != 10 || len(report.Mismatches) != 0 || len(report.Invalid) != 0 {
		t.Fatalf("report %+v", report)
	}
	testkit.RequireMatched(t, report)
}

func TestCheckEdgesUsesFreshDriverPerPath(t *testing.T) {
	s := suite(t, "counter")
	created := 0
	report, err := s.CheckEdges(context.Background(), func() idealis.Driver { created++; return counter(false)() }, 0)
	if err != nil {
		t.Fatal(err)
	}
	if created != report.Checked {
		t.Fatalf("%d drivers for %d paths", created, report.Checked)
	}
}

func TestCheckEdgesReportsMismatchWithActionsAndObservations(t *testing.T) {
	s := suite(t, "counter")
	report, err := s.CheckEdges(context.Background(), counter(true), 0)
	if err != nil {
		t.Fatal(err)
	}
	if len(report.Mismatches) != 3 {
		t.Fatalf("mismatches %d, want one per dec edge", len(report.Mismatches))
	}
	message := testkit.FormatMismatch(report.Mismatches[0])
	for _, part := range []string{"inc → dec", "expected", `"value":"0"`, "actual", `"value":"1"`} {
		if !strings.Contains(message, part) {
			t.Fatalf("missing %q in\n%s", part, message)
		}
	}
	stopped, err := s.CheckEdges(context.Background(), counter(true), 1)
	if err != nil {
		t.Fatal(err)
	}
	if len(stopped.Mismatches) != 1 || stopped.Checked >= report.Checked {
		t.Fatalf("stopAfter ignored: %+v", stopped)
	}
}

func TestRequireMatchedFailsOnMismatchAndOnNothingChecked(t *testing.T) {
	s := suite(t, "counter")
	report, err := s.CheckEdges(context.Background(), counter(true), 0)
	if err != nil {
		t.Fatal(err)
	}
	probe := &recorder{}
	testkit.RequireMatched(probe, report)
	if !probe.failed {
		t.Fatal("mismatch passed")
	}
	probe = &recorder{}
	testkit.RequireMatched(probe, testkit.Report{})
	if !probe.failed {
		t.Fatal("empty report passed")
	}
}

func TestNondeterministicGuessesBecomeInvalidNotMatched(t *testing.T) {
	s := suite(t, "coin")
	report, err := s.CheckEdges(context.Background(), coin("tails"), 0)
	if err != nil {
		t.Fatal(err)
	}
	// "flip → take-h" cannot run when the implementation lands on tails.
	if report.Checked != 4 || len(report.Mismatches) != 0 || len(report.Invalid) != 1 {
		t.Fatalf("report %+v", report)
	}
	walks, err := s.RandomWalks(context.Background(), coin("heads", "tails"), testkit.WalkOptions{Seed: 3, Cases: 16, MinLength: 1, MaxLength: 6})
	if err != nil {
		t.Fatal(err)
	}
	if walks.Checked != 16 || len(walks.Mismatches) != 0 || walks.Matched() == 0 {
		t.Fatalf("walks %+v", walks)
	}
}

func TestRandomWalksFindBrokenImplementation(t *testing.T) {
	s := suite(t, "counter")
	report, err := s.RandomWalks(context.Background(), counter(true), testkit.WalkOptions{Seed: 1, Cases: 32, MinLength: 4, MaxLength: 12})
	if err != nil {
		t.Fatal(err)
	}
	if len(report.Mismatches) == 0 {
		t.Fatal("random walks missed the dropped dec")
	}
}

func TestDriverErrorIsReturned(t *testing.T) {
	s := suite(t, "counter")
	failing := func() idealis.Driver {
		return idealis.Driver{
			Reset: func(context.Context) (idealis.Value, error) { return idealis.ValueOf(0) },
			Step: func(context.Context, idealis.Value) (idealis.Value, error) {
				return nil, context.DeadlineExceeded
			},
		}
	}
	if _, err := s.CheckEdges(context.Background(), failing, 0); err == nil || !strings.Contains(err.Error(), "inc") {
		t.Fatalf("driver error not reported with its path: %v", err)
	}
}

// recorder is a testing.TB that records failures instead of failing the test.
type recorder struct {
	testing.TB
	failed bool
}

func (r *recorder) Helper()               {}
func (r *recorder) Errorf(string, ...any) { r.failed = true }
func (r *recorder) Logf(string, ...any)   {}
func (r *recorder) Fatalf(string, ...any) { r.failed = true }
