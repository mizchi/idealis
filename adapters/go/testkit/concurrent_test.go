package testkit_test

import (
	"context"
	"strings"
	"sync"
	"testing"
	"time"

	"github.com/mizchi/idealis/adapters/go/testkit"
)

// sharedCounter is the implementation under test. racy splits read and write
// with a yield point, the classic lost update.
type sharedCounter struct {
	mu sync.Mutex
	n  int
}

func (c *sharedCounter) racyInc(yield func(string)) int {
	c.mu.Lock()
	v := c.n
	c.mu.Unlock()
	yield("read")
	c.mu.Lock()
	c.n = v + 1
	c.mu.Unlock()
	return v + 1
}

func (c *sharedCounter) lockedInc(yield func(string)) int {
	yield("before-lock")
	c.mu.Lock()
	defer c.mu.Unlock()
	c.n++
	return c.n
}

// incTwice runs two actors that each increment once and checks the recorded history.
func incTwice(t *testing.T, s *testkit.Suite, inc func(*sharedCounter, func(string)) int, pick testkit.Pick) (string, *testkit.Scheduler, *testkit.HistoryRecorder) {
	t.Helper()
	history, err := s.NewHistory(0)
	if err != nil {
		t.Fatal(err)
	}
	shared := &sharedCounter{}
	scheduler := testkit.NewScheduler()
	for _, actor := range []string{"a", "b"} {
		scheduler.Go(actor, func(yield func(string)) {
			id := history.Invoke(actor, "inc")
			history.Return(id, inc(shared, yield))
		})
	}
	if err := scheduler.Run(pick); err != nil {
		t.Fatal(err)
	}
	result, err := s.CheckHistory(context.Background(), history, 0)
	if err != nil {
		t.Fatal(err)
	}
	return result.Status, scheduler, history
}

// interleave runs every actor to its first yield before letting anyone continue.
var interleave = testkit.PickPrefer(func(p testkit.Point) bool { return p.Label == "start" }, testkit.PickFirst)

func TestSchedulerExposesLostUpdateAsNonLinearizable(t *testing.T) {
	s := suite(t, "counter")
	status, scheduler, history := incTwice(t, s, (*sharedCounter).racyInc, interleave)
	if status != "not-linearizable" {
		t.Fatalf("racy counter: %s\n%s", status, history.Describe())
	}
	if got := strings.Join(scheduler.Trace, " "); got != "a@start b@start a@read b@read" {
		t.Fatalf("trace %s", got)
	}
	if !strings.Contains(history.Describe(), `return a#1`) {
		t.Fatalf("describe:\n%s", history.Describe())
	}
	status, _, history = incTwice(t, s, (*sharedCounter).lockedInc, interleave)
	if status != "linearizable" {
		t.Fatalf("locked counter: %s\n%s", status, history.Describe())
	}
}

func TestSeededPicksReproduceAndFindTheRace(t *testing.T) {
	s := suite(t, "counter")
	found := false
	for _, seed := range testkit.Seeds(t, 16) {
		status, first, _ := incTwice(t, s, (*sharedCounter).racyInc, testkit.PickRandom(uint64(seed)))
		_, again, _ := incTwice(t, s, (*sharedCounter).racyInc, testkit.PickRandom(uint64(seed)))
		if strings.Join(first.Trace, " ") != strings.Join(again.Trace, " ") {
			t.Fatalf("seed %d is not reproducible", seed)
		}
		found = found || status == "not-linearizable"
		if locked, _, history := incTwice(t, s, (*sharedCounter).lockedInc, testkit.PickRandom(uint64(seed))); locked != "linearizable" {
			t.Fatalf("seed %d locked counter: %s\n%s", seed, locked, history.Describe())
		}
	}
	if !found {
		t.Fatal("no seed exposed the lost update")
	}
}

func TestPickFirstRunsActorsSerially(t *testing.T) {
	s := suite(t, "counter")
	status, scheduler, _ := incTwice(t, s, (*sharedCounter).racyInc, testkit.PickFirst)
	if status != "linearizable" {
		t.Fatalf("serial racy counter: %s", status)
	}
	if got := testkit.FormatTrace(scheduler.Trace); got != "a@start..(2) b@start..(2)" {
		t.Fatalf("trace %s", got)
	}
}

func TestYieldWhileHoldingMutexTimesOut(t *testing.T) {
	var mu sync.Mutex
	scheduler := testkit.NewScheduler()
	scheduler.Timeout = 100 * time.Millisecond
	for _, actor := range []string{"a", "b"} {
		scheduler.Go(actor, func(yield func(string)) {
			mu.Lock()
			yield("holding")
			mu.Unlock()
		})
	}
	err := scheduler.Run(testkit.PickPrefer(func(p testkit.Point) bool { return p.Label == "start" }, testkit.PickFirst))
	if err == nil || !strings.Contains(err.Error(), "deadlock") || !strings.Contains(err.Error(), "a@start b@start") {
		t.Fatalf("deadlock not reported: %v", err)
	}
}

func TestSchedulerReportsPanicsAndBadPicks(t *testing.T) {
	scheduler := testkit.NewScheduler()
	scheduler.Go("a", func(yield func(string)) { panic("boom") })
	if err := scheduler.Run(testkit.PickFirst); err == nil || !strings.Contains(err.Error(), "boom") {
		t.Fatalf("panic not reported: %v", err)
	}
	scheduler = testkit.NewScheduler()
	scheduler.Go("a", func(yield func(string)) {})
	if err := scheduler.Run(func([]testkit.Point) int { return 5 }); err == nil {
		t.Fatal("out-of-range pick accepted")
	}
	if err := scheduler.Run(testkit.PickFirst); err == nil {
		t.Fatal("second Run accepted")
	}
}

func TestRunFreeRunsBodiesConcurrently(t *testing.T) {
	shared := &sharedCounter{}
	testkit.RunFree(map[string]func(func(string)){
		"a": func(yield func(string)) { shared.lockedInc(yield) },
		"b": func(yield func(string)) { shared.lockedInc(yield) },
	})
	if shared.n != 2 {
		t.Fatalf("n=%d", shared.n)
	}
}

func TestHistoryRecorderEndings(t *testing.T) {
	s := suite(t, "counter")
	history, err := s.NewHistory(0)
	if err != nil {
		t.Fatal(err)
	}
	failed := history.Invoke("a", "inc")
	history.Fail(failed)
	unknown := history.Invoke("b", "inc")
	history.Unknown(unknown)
	cancelled := history.Invoke("c", "dec")
	history.Cancel(cancelled)
	read := history.Invoke("d", "read")
	history.Return(read, 1)
	recorded := history.History()
	if recorded.Format != "modelt.concurrent-history" || recorded.Version != 1 || recorded.Model != "bounded-counter" {
		t.Fatalf("header %+v", recorded)
	}
	var kinds []string
	for _, event := range recorded.Events {
		kinds = append(kinds, event.Kind)
	}
	if got := strings.Join(kinds, ","); got != "invoke,fail,invoke,unknown,invoke,cancel,invoke,return" {
		t.Fatalf("kinds %s", got)
	}
	// The unknown inc may have taken effect, so reading 1 is linearizable.
	result, err := s.CheckHistory(context.Background(), history, 0)
	if err != nil || result.Status != "linearizable" {
		t.Fatalf("%+v %v\n%s", result, err, history.Describe())
	}
}
