package testkit

import (
	"context"
	"fmt"
	"strings"
	"sync"

	idealis "github.com/mizchi/idealis/adapters/go"
)

// DefaultHistoryBudget is the node budget CheckHistory uses when given 0.
// An inconclusive result means the budget ran out; it is not a pass.
const DefaultHistoryBudget = 2_000_000

// HistoryRecorder records a modelt.concurrent-history v1. Events are ordered by the
// recorder's lock, i.e. real time as seen by one observer. Record Invoke immediately
// before calling the operation and the ending immediately after it returns; narrowing
// the interval produces not-linearizable results that are not implementation bugs.
// All methods are safe for concurrent use.
type HistoryRecorder struct {
	mu      sync.Mutex
	model   string
	initial idealis.Value
	events  []idealis.HistoryEvent
	next    int
}

// NewHistoryRecorder starts a history for model with the given initial observation.
func NewHistoryRecorder(model string, initial any) (*HistoryRecorder, error) {
	value, err := idealis.ValueOf(initial)
	if err != nil {
		return nil, err
	}
	return &HistoryRecorder{model: model, initial: value}, nil
}

// NewHistory starts a history named after the suite's model.
func (suite *Suite) NewHistory(initial any) (*HistoryRecorder, error) {
	return NewHistoryRecorder(suite.Graph.Name, initial)
}

func mustValue(input any) idealis.Value {
	value, err := idealis.ValueOf(input)
	if err != nil {
		panic(fmt.Sprintf("testkit: history value %v: %v", input, err))
	}
	return value
}

// Invoke records the start of an operation and returns its id "<prefix>#<n>".
// It panics if action cannot be encoded as a portable value.
func (recorder *HistoryRecorder) Invoke(prefix string, action any) string {
	value := mustValue(action)
	recorder.mu.Lock()
	defer recorder.mu.Unlock()
	recorder.next++
	id := fmt.Sprintf("%s#%d", prefix, recorder.next)
	recorder.events = append(recorder.events, idealis.HistoryEvent{Kind: "invoke", ID: id, Action: value})
	return id
}

// Return records a definite response.
func (recorder *HistoryRecorder) Return(id string, observation any) {
	value := mustValue(observation)
	recorder.append(idealis.HistoryEvent{Kind: "return", ID: id, Observation: value})
}

// Fail records a definite failure: the operation took no effect.
func (recorder *HistoryRecorder) Fail(id string) { recorder.end("fail", id) }

// Unknown records an operation whose effect is undetermined (e.g. a timeout).
func (recorder *HistoryRecorder) Unknown(id string) { recorder.end("unknown", id) }

// Cancel records a cancelled operation whose effect is undetermined.
func (recorder *HistoryRecorder) Cancel(id string) { recorder.end("cancel", id) }

func (recorder *HistoryRecorder) end(kind, id string) {
	recorder.append(idealis.HistoryEvent{Kind: kind, ID: id})
}

func (recorder *HistoryRecorder) append(event idealis.HistoryEvent) {
	recorder.mu.Lock()
	defer recorder.mu.Unlock()
	recorder.events = append(recorder.events, event)
}

// History returns a snapshot of the recorded history.
func (recorder *HistoryRecorder) History() idealis.ConcurrentHistory {
	recorder.mu.Lock()
	defer recorder.mu.Unlock()
	return idealis.ConcurrentHistory{
		Format: "modelt.concurrent-history", Version: 1, Model: recorder.model, Initial: recorder.initial,
		Events: append([]idealis.HistoryEvent{}, recorder.events...),
	}
}

// Describe renders one event per line.
func (recorder *HistoryRecorder) Describe() string {
	history := recorder.History()
	var builder strings.Builder
	for _, event := range history.Events {
		switch event.Kind {
		case "invoke":
			fmt.Fprintf(&builder, "  invoke %-12s %s\n", event.ID, Describe([]idealis.Value{event.Action}))
		case "return":
			fmt.Fprintf(&builder, "  return %-12s → %s\n", event.ID, Describe([]idealis.Value{event.Observation}))
		default:
			fmt.Fprintf(&builder, "  %-6s %s\n", event.Kind, event.ID)
		}
	}
	return builder.String()
}

// CheckHistory asks the core whether the recorded history is linearizable.
// maxNodes 0 means DefaultHistoryBudget.
func (suite *Suite) CheckHistory(ctx context.Context, recorder *HistoryRecorder, maxNodes uint32) (idealis.ConcurrentResult, error) {
	if maxNodes == 0 {
		maxNodes = DefaultHistoryBudget
	}
	return suite.Model.CheckHistory(ctx, recorder.History(), maxNodes)
}
