package testkit

import (
	"context"

	idealis "github.com/mizchi/idealis/adapters/go"
)

// StringDriver wraps an implementation whose actions and observations are strings.
// Non-string actions are rejected as Driver errors.
func StringDriver(reset func() (string, error), step func(action string) (string, error)) idealis.Driver {
	encode := func(observation string, err error) (idealis.Value, error) {
		if err != nil {
			return nil, err
		}
		return idealis.ValueOf(observation)
	}
	return idealis.Driver{
		Reset: func(context.Context) (idealis.Value, error) { return encode(reset()) },
		Step: func(_ context.Context, action idealis.Value) (idealis.Value, error) {
			name, err := StringOf(action)
			if err != nil {
				return nil, err
			}
			return encode(step(name))
		},
	}
}
