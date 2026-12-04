package main

import (
	"bufio"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os/exec"

	idealis "github.com/mizchi/idealis/adapters/go"
)

// nativeCore is the measurement prototype of a separate-process core: the
// idealis-core bin dispatches one JSON request per line with the same Rust
// Engine the Wasm export uses. It is not part of the adapter API.
type nativeCore struct {
	cmd       *exec.Cmd
	in        io.WriteCloser
	out       *bufio.Reader
	exchanges int
}

type nativeMessage struct {
	Kind    string           `json:"kind"`
	Code    string           `json:"code"`
	Message string           `json:"message"`
	Value   json.RawMessage  `json:"value"`
	Handle  uint32           `json:"handle"`
	Results []idealis.Result `json:"results"`
	Effect  struct {
		Kind   string         `json:"kind"`
		ID     uint32         `json:"id"`
		Action idealis.Value  `json:"action"`
		Result idealis.Result `json:"result"`
	} `json:"effect"`
}

func startNative(path string) (*nativeCore, error) {
	cmd := exec.Command(path)
	in, err := cmd.StdinPipe()
	if err != nil {
		return nil, err
	}
	out, err := cmd.StdoutPipe()
	if err != nil {
		return nil, err
	}
	if err := cmd.Start(); err != nil {
		return nil, err
	}
	return &nativeCore{cmd: cmd, in: in, out: bufio.NewReaderSize(out, 1<<20)}, nil
}

func (core *nativeCore) Close() error {
	_ = core.in.Close()
	return core.cmd.Wait()
}

func (core *nativeCore) exchange(request any) (nativeMessage, error) {
	core.exchanges++
	line, err := json.Marshal(struct {
		Version uint32 `json:"version"`
		Request any    `json:"request"`
	}{1, request})
	if err != nil {
		return nativeMessage{}, err
	}
	if _, err := core.in.Write(append(line, '\n')); err != nil {
		return nativeMessage{}, err
	}
	reply, err := core.out.ReadBytes('\n')
	if err != nil {
		return nativeMessage{}, err
	}
	var message nativeMessage
	if err := json.Unmarshal(reply, &message); err != nil {
		return nativeMessage{}, err
	}
	if message.Kind == "error" {
		return nativeMessage{}, fmt.Errorf("native %s: %s", message.Code, message.Message)
	}
	return message, nil
}

func (core *nativeCore) LoadModel(model json.RawMessage) (uint32, error) {
	message, err := core.exchange(map[string]any{"kind": "load-model", "model": model})
	return message.Handle, err
}

func (core *nativeCore) CheckHistories(handle uint32, traces []idealis.Trace) ([]idealis.Result, error) {
	message, err := core.exchange(map[string]any{"kind": "check-loaded", "handle": handle, "traces": traces})
	return message.Results, err
}

func (core *nativeCore) Canonicalize(value idealis.Value) (idealis.Value, error) {
	message, err := core.exchange(map[string]any{"kind": "canonicalize", "value": value})
	return message.Value, err
}

// Check mirrors the adapter's effect loop for driver callbacks only.
func (core *nativeCore) Check(ctx context.Context, handle uint32, driver idealis.Driver, actions []idealis.Value) (idealis.Result, error) {
	if actions == nil {
		actions = []idealis.Value{}
	}
	message, err := core.exchange(map[string]any{"kind": "start-loaded", "handle": handle, "actions": actions})
	if err != nil {
		return idealis.Result{}, err
	}
	for {
		if message.Kind != "effect" {
			return idealis.Result{}, fmt.Errorf("expected effect, received %s", message.Kind)
		}
		var observation idealis.Value
		switch message.Effect.Kind {
		case "done":
			return message.Effect.Result, nil
		case "driver-reset":
			observation, err = driver.Reset(ctx)
		case "driver-step":
			observation, err = driver.Step(ctx, message.Effect.Action)
		default:
			return idealis.Result{}, errors.New("unexpected effect " + message.Effect.Kind)
		}
		if err != nil {
			return idealis.Result{}, err
		}
		message, err = core.exchange(map[string]any{"kind": "resume", "id": message.Effect.ID,
			"response": map[string]any{"kind": "observation", "observation": observation}})
		if err != nil {
			return idealis.Result{}, err
		}
	}
}
