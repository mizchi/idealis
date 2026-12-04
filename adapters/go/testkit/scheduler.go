package testkit

import (
	"errors"
	"fmt"
	"math/rand/v2"
	"slices"
	"strings"
	"sync"
	"time"
)

// Scheduler is a cooperative scheduler. Each actor runs in its own goroutine, but
// only one actor runs at a time and control changes only where an actor calls
// yield(label). The Pick function chooses who runs next, so an interleaving can be
// forced and replayed from a seed.
//
// Goroutines started by the implementation itself are not controlled; wait for them
// within one actor segment. Do not call yield while holding a mutex: the next actor
// blocks on that mutex, never reaches a yield point, and Run fails after Timeout
// reporting a deadlock. The blocked goroutines are leaked.
type Scheduler struct {
	// Timeout bounds how long one segment may run before Run reports a deadlock.
	Timeout time.Duration
	// Trace lists executed segments as "actor@label", label being where it was parked.
	Trace []string

	actors  []string
	bodies  map[string]func(yield func(label string))
	grants  map[string]chan struct{}
	updates chan update
	started bool
}

// Point is a parked actor and the label it yielded at ("start" before its body runs).
type Point struct{ Actor, Label string }

// Pick returns the index of the parked actor to run next. parked is sorted by actor.
type Pick func(parked []Point) int

type update struct {
	actor, label string
	done         bool
	panicked     any
}

// NewScheduler returns a scheduler with a 30 second segment timeout.
func NewScheduler() *Scheduler {
	return &Scheduler{
		Timeout: 30 * time.Second,
		bodies:  map[string]func(func(string)){},
		grants:  map[string]chan struct{}{},
		updates: make(chan update),
	}
}

// Go registers an actor. Its body starts parked at "start" when Run begins.
func (scheduler *Scheduler) Go(actor string, body func(yield func(label string))) {
	if _, exists := scheduler.bodies[actor]; exists {
		panic(fmt.Sprintf("testkit: duplicate actor %q", actor))
	}
	scheduler.actors = append(scheduler.actors, actor)
	scheduler.bodies[actor] = body
	scheduler.grants[actor] = make(chan struct{})
}

// Run executes segments chosen by pick until every actor finishes. It reports a
// timeout (deadlock), a panicking actor, an actor running outside its turn and an
// out-of-range pick as errors. A Scheduler runs once.
func (scheduler *Scheduler) Run(pick Pick) error {
	if scheduler.started {
		return errors.New("testkit: scheduler already ran")
	}
	scheduler.started = true
	for _, actor := range scheduler.actors {
		go scheduler.actor(actor)
	}
	parked := map[string]string{}
	for range scheduler.actors {
		message, err := scheduler.receive()
		if err != nil {
			return err
		}
		parked[message.actor] = message.label
	}
	for len(parked) > 0 {
		points := make([]Point, 0, len(parked))
		for actor, label := range parked {
			points = append(points, Point{actor, label})
		}
		slices.SortFunc(points, func(a, b Point) int { return strings.Compare(a.Actor, b.Actor) })
		index := pick(points)
		if index < 0 || index >= len(points) {
			return fmt.Errorf("testkit: pick returned %d for %v", index, points)
		}
		chosen := points[index]
		scheduler.Trace = append(scheduler.Trace, chosen.Actor+"@"+chosen.Label)
		delete(parked, chosen.Actor)
		scheduler.grants[chosen.Actor] <- struct{}{}
		message, err := scheduler.receive()
		if err != nil {
			return err
		}
		if message.actor != chosen.Actor {
			return fmt.Errorf("testkit: %s ran while %s held the turn (yield called outside its actor?)", message.actor, chosen.Actor)
		}
		if message.done {
			if message.panicked != nil {
				return fmt.Errorf("testkit: actor %s panicked: %v\ntrace: %s", message.actor, message.panicked, strings.Join(scheduler.Trace, " "))
			}
			continue
		}
		parked[message.actor] = message.label
	}
	return nil
}

func (scheduler *Scheduler) actor(name string) {
	grant := scheduler.grants[name]
	yield := func(label string) {
		scheduler.updates <- update{actor: name, label: label}
		<-grant
	}
	defer func() {
		scheduler.updates <- update{actor: name, done: true, panicked: recover()}
	}()
	yield("start")
	scheduler.bodies[name](yield)
}

func (scheduler *Scheduler) receive() (update, error) {
	timer := time.NewTimer(scheduler.Timeout)
	defer timer.Stop()
	select {
	case message := <-scheduler.updates:
		return message, nil
	case <-timer.C:
		return update{}, fmt.Errorf("testkit: no actor reached a yield point within %v (deadlock? do not yield while holding a mutex)\ntrace: %s",
			scheduler.Timeout, strings.Join(scheduler.Trace, " "))
	}
}

// PickFirst always runs the first parked actor by name: actors run one after another.
func PickFirst([]Point) int { return 0 }

// PickRandom picks uniformly with a fixed seed.
func PickRandom(seed uint64) Pick {
	random := rand.New(rand.NewPCG(seed, 0x1de41))
	return func(parked []Point) int { return random.IntN(len(parked)) }
}

// PickPrefer runs the first parked actor matching prefer, otherwise defers to fallback.
func PickPrefer(prefer func(Point) bool, fallback Pick) Pick {
	return func(parked []Point) int {
		for index, point := range parked {
			if prefer(point) {
				return index
			}
		}
		return fallback(parked)
	}
}

// RunFree runs every body truly in parallel with a no-op yield, leaving the schedule
// to the Go runtime. Use it as a stress companion to Scheduler.
func RunFree(bodies map[string]func(yield func(label string))) {
	var group sync.WaitGroup
	for _, body := range bodies {
		group.Add(1)
		go func() {
			defer group.Done()
			body(func(string) {})
		}()
	}
	group.Wait()
}

// FormatTrace shortens consecutive segments of the same actor to "first..(count)".
func FormatTrace(trace []string) string {
	actor := func(segment string) string { name, _, _ := strings.Cut(segment, "@"); return name }
	var out []string
	for start := 0; start < len(trace); {
		end := start
		for end < len(trace) && actor(trace[end]) == actor(trace[start]) {
			end++
		}
		if end-start == 1 {
			out = append(out, trace[start])
		} else {
			out = append(out, fmt.Sprintf("%s..(%d)", trace[start], end-start))
		}
		start = end
	}
	return strings.Join(out, " ")
}
