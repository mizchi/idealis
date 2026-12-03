// Command bench measures where the Go adapter spends time: wazero start-up,
// per-exchange overhead, the checking kernel and the Driver. See evals/plans/go-core.md.
package main

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"flag"
	"fmt"
	"os"
	"slices"
	"strings"
	"time"

	idealis "github.com/mizchi/idealis/adapters/go"
	"github.com/tetratelabs/wazero"
)

func main() {
	if len(os.Args) < 2 {
		fail(fmt.Errorf("usage: bench cold|second|warm ..."))
	}
	var err error
	switch os.Args[1] {
	case "cold":
		err = cold(os.Args[2:])
	case "second":
		err = second(os.Args[2:])
	case "warm":
		err = warm(os.Args[2:])
	default:
		err = fmt.Errorf("unknown mode %q", os.Args[1])
	}
	if err != nil {
		fail(err)
	}
}

func fail(err error) {
	fmt.Fprintln(os.Stderr, err)
	os.Exit(1)
}

func ms(duration time.Duration) float64 { return float64(duration.Nanoseconds()) / 1e6 }

func emit(value any) error { return json.NewEncoder(os.Stdout).Encode(value) }

// phases replicates idealis.New step by step so each wazero phase is timed alone.
func phases(ctx context.Context, wasm []byte, cache wazero.CompilationCache) (map[string]float64, wazero.Runtime, error) {
	config := wazero.NewRuntimeConfig().WithCloseOnContextDone(true)
	if cache != nil {
		config = config.WithCompilationCache(cache)
	}
	out := map[string]float64{}
	started := time.Now()
	runtime := wazero.NewRuntimeWithConfig(ctx, config)
	out["runtimeMs"] = ms(time.Since(started))
	started = time.Now()
	compiled, err := runtime.CompileModule(ctx, wasm)
	if err != nil {
		return nil, runtime, err
	}
	out["compileMs"] = ms(time.Since(started))
	started = time.Now()
	module, err := runtime.InstantiateModule(ctx, compiled, wazero.NewModuleConfig())
	if err != nil {
		return nil, runtime, err
	}
	results, err := module.ExportedFunction("modelt_abi_version").Call(ctx)
	if err != nil || len(results) != 1 || results[0] != 1 {
		return nil, runtime, fmt.Errorf("ABI check failed: %v %v", results, err)
	}
	out["instantiateMs"] = ms(time.Since(started))
	out["totalMs"] = out["runtimeMs"] + out["compileMs"] + out["instantiateMs"]
	return out, runtime, nil
}

// cold <wasm> <none|dir> [cacheDir]: one fresh process per sample, run by the driver script.
func cold(args []string) error {
	if len(args) < 2 {
		return fmt.Errorf("cold <wasm> <none|dir> [cacheDir]")
	}
	ctx := context.Background()
	wasm, err := os.ReadFile(args[0])
	if err != nil {
		return err
	}
	var cache wazero.CompilationCache
	if args[1] == "dir" {
		if cache, err = wazero.NewCompilationCacheWithDir(args[2]); err != nil {
			return err
		}
	}
	out, runtime, err := phases(ctx, wasm, cache)
	if err != nil {
		return err
	}
	if err := runtime.Close(ctx); err != nil {
		return err
	}
	return emit(map[string]any{"mode": "cold", "race": race, "cache": args[1], "phases": out})
}

// second <wasm>: the cost of another core in the same process, with and without an in-memory cache.
func second(args []string) error {
	ctx := context.Background()
	wasm, err := os.ReadFile(args[0])
	if err != nil {
		return err
	}
	rows := []map[string]any{}
	for _, shared := range []bool{false, true} {
		var cache wazero.CompilationCache
		if shared {
			cache = wazero.NewCompilationCache()
		}
		for index := range 6 {
			out, runtime, err := phases(ctx, wasm, cache)
			if err != nil {
				return err
			}
			if err := runtime.Close(ctx); err != nil {
				return err
			}
			rows = append(rows, map[string]any{"memoryCache": shared, "index": index, "phases": out})
		}
	}
	return emit(map[string]any{"mode": "second", "race": race, "rows": rows})
}

type sample struct {
	Workload string  `json:"workload"`
	Strategy string  `json:"strategy"`
	Sample   int     `json:"sample"`
	Ns       int64   `json:"ns"`
	DriverNs int64   `json:"driverNs"`
	Paths    int     `json:"paths"`
	Calls    int     `json:"calls,omitempty"`
	Order    int     `json:"order"`
	PerPath  float64 `json:"perPathUs"`
}

type loadSummary struct {
	Name      string            `json:"name"`
	Paths     int               `json:"paths"`
	Actions   int               `json:"actions"`
	Exchanges int               `json:"exchanges"`
	Statuses  map[string]int    `json:"statuses"`
	Digests   map[string]string `json:"digests"`
}

func digest(value any) string {
	bytes, err := json.Marshal(value)
	if err != nil {
		panic(err)
	}
	sum := sha256.Sum256(bytes)
	return hex.EncodeToString(sum[:])
}

type runner struct {
	ctx    context.Context
	wasm   []byte
	core   *idealis.Core
	native *nativeCore
}

// strategy runs every path of load and returns the results in path order.
func (r *runner) strategy(name string, load workload, clock *timed) ([]idealis.Result, int, error) {
	newDriver := clock.newDriver(load)
	results := make([]idealis.Result, 0, len(load.Paths))
	switch name {
	case "shared":
		model, err := r.core.LoadModel(r.ctx, load.Artifact)
		if err != nil {
			return nil, 0, err
		}
		for _, path := range load.Paths {
			result, err := model.Check(r.ctx, newDriver(), path)
			if err != nil {
				return nil, 0, err
			}
			results = append(results, result)
		}
		return results, 0, model.Close(r.ctx)
	case "reload":
		for _, path := range load.Paths {
			model, err := r.core.LoadModel(r.ctx, load.Artifact)
			if err != nil {
				return nil, 0, err
			}
			result, err := model.Check(r.ctx, newDriver(), path)
			if err != nil {
				return nil, 0, err
			}
			if err := model.Close(r.ctx); err != nil {
				return nil, 0, err
			}
			results = append(results, result)
		}
	case "finite":
		for _, path := range load.Paths {
			result, err := r.core.CheckFinite(r.ctx, load.Artifact, newDriver(), path)
			if err != nil {
				return nil, 0, err
			}
			results = append(results, result)
		}
	case "new-core":
		for _, path := range load.Paths {
			core, err := idealis.New(r.ctx, r.wasm)
			if err != nil {
				return nil, 0, err
			}
			model, err := core.LoadModel(r.ctx, load.Artifact)
			if err != nil {
				return nil, 0, err
			}
			result, err := model.Check(r.ctx, newDriver(), path)
			if err != nil {
				return nil, 0, err
			}
			if err := core.Close(r.ctx); err != nil {
				return nil, 0, err
			}
			results = append(results, result)
		}
	case "native-proto":
		before := r.native.exchanges
		handle, err := r.native.LoadModel(load.Artifact)
		if err != nil {
			return nil, 0, err
		}
		for _, path := range load.Paths {
			result, err := r.native.Check(r.ctx, handle, newDriver(), path)
			if err != nil {
				return nil, 0, err
			}
			results = append(results, result)
		}
		if _, err := r.native.exchange(map[string]any{"kind": "release-model", "handle": handle}); err != nil {
			return nil, 0, err
		}
		return results, r.native.exchanges - before, nil
	default:
		return nil, 0, fmt.Errorf("unknown strategy %q", name)
	}
	return results, 0, nil
}

func (r *runner) kernel(name string, load workload, traces []idealis.Trace) ([]idealis.Result, error) {
	switch name {
	case "histories-wasm":
		model, err := r.core.LoadModel(r.ctx, load.Artifact)
		if err != nil {
			return nil, err
		}
		results, err := model.CheckHistories(r.ctx, traces)
		if err != nil {
			return nil, err
		}
		return results, model.Close(r.ctx)
	case "histories-native":
		handle, err := r.native.LoadModel(load.Artifact)
		if err != nil {
			return nil, err
		}
		results, err := r.native.CheckHistories(handle, traces)
		if err != nil {
			return nil, err
		}
		_, err = r.native.exchange(map[string]any{"kind": "release-model", "handle": handle})
		return results, err
	}
	return nil, fmt.Errorf("unknown kernel %q", name)
}

// warm -wasm X -native Y -specs Z [-samples N -warmup W -only a,b -workloads a,b]
func warm(args []string) error {
	flags := flag.NewFlagSet("warm", flag.ContinueOnError)
	wasmPath := flags.String("wasm", "", "core Wasm")
	nativePath := flags.String("native", "", "idealis-core bin")
	specs := flags.String("specs", "", "stdio-driver specs dir")
	samples := flags.Int("samples", 10, "measured samples")
	warmup := flags.Int("warmup", 3, "warmup samples")
	only := flags.String("only", "", "comma-separated strategies")
	onlyLoads := flags.String("workloads", "", "comma-separated workloads")
	fixedCalls := flags.Int("fixed", 1000, "canonicalize calls per fixed-cost sample")
	if err := flags.Parse(args); err != nil {
		return err
	}
	ctx := context.Background()
	wasm, err := os.ReadFile(*wasmPath)
	if err != nil {
		return err
	}
	core, err := idealis.New(ctx, wasm)
	if err != nil {
		return err
	}
	defer core.Close(ctx)
	r := &runner{ctx: ctx, wasm: wasm, core: core}
	strategies := []string{"shared", "reload", "finite", "new-core", "native-proto", "histories-wasm", "histories-native"}
	if *only != "" {
		strategies = strings.Split(*only, ",")
	}
	usesNative := slices.ContainsFunc(strategies, func(name string) bool { return strings.Contains(name, "native") })
	if usesNative {
		if r.native, err = startNative(*nativePath); err != nil {
			return err
		}
		defer r.native.Close()
	}
	loads, err := workloads(*specs)
	if err != nil {
		return err
	}
	var summaries []loadSummary
	var rows []sample
	for _, load := range loads {
		if *onlyLoads != "" && !slices.Contains(strings.Split(*onlyLoads, ","), load.Name) {
			continue
		}
		active := []string{}
		for _, name := range strategies {
			if name == "new-core" && load.Name != "counter-edges" {
				continue
			}
			active = append(active, name)
		}
		summary := loadSummary{Name: load.Name, Paths: len(load.Paths), Statuses: map[string]int{}, Digests: map[string]string{}}
		for _, path := range load.Paths {
			summary.Actions += len(path)
		}
		// The reference run fixes the verdicts and the traces the kernel checks, outside the clock.
		reference, _, err := r.strategy("shared", load, &timed{})
		if err != nil {
			return fmt.Errorf("%s shared: %w", load.Name, err)
		}
		traces := make([]idealis.Trace, len(reference))
		for index, result := range reference {
			summary.Statuses[result.Status]++
			traces[index] = result.Trace
		}
		if err := expectStatuses(load, summary.Statuses); err != nil {
			return err
		}
		for round := -*warmup; round < *samples; round++ {
			for offset := range active {
				name := active[(offset+max(round, 0))%len(active)]
				clock := &timed{}
				started := time.Now()
				var results []idealis.Result
				calls := 0
				if strings.HasPrefix(name, "histories-") {
					results, err = r.kernel(name, load, traces)
				} else {
					results, calls, err = r.strategy(name, load, clock)
				}
				elapsed := time.Since(started)
				if err != nil {
					return fmt.Errorf("%s %s: %w", load.Name, name, err)
				}
				hash := digest(results)
				if previous, ok := summary.Digests[name]; ok && previous != hash {
					return fmt.Errorf("%s %s: results changed between samples", load.Name, name)
				}
				summary.Digests[name] = hash
				if name == "native-proto" {
					summary.Exchanges = calls
				}
				if round >= 0 {
					rows = append(rows, sample{Workload: load.Name, Strategy: name, Sample: round, Ns: elapsed.Nanoseconds(),
						DriverNs: clock.driver.Nanoseconds(), Paths: len(load.Paths), Calls: calls, Order: offset,
						PerPath: float64(elapsed.Nanoseconds()-clock.driver.Nanoseconds()) / 1e3 / float64(len(load.Paths))})
				}
			}
		}
		// Every checking strategy must reproduce the reference verdicts and traces exactly.
		want := digest(reference)
		for name, got := range summary.Digests {
			if got != want {
				return fmt.Errorf("%s: %s differs from the shared Wasm reference", load.Name, name)
			}
		}
		summaries = append(summaries, summary)
	}
	fixed := []map[string]any{}
	one, err := idealis.ValueOf(1)
	if err != nil {
		return err
	}
	for _, target := range []string{"wasm", "native"} {
		if target == "native" && r.native == nil {
			continue
		}
		for round := -1; round < *samples; round++ {
			started := time.Now()
			for range *fixedCalls {
				if target == "wasm" {
					_, err = core.Canonicalize(ctx, one)
				} else {
					_, err = r.native.Canonicalize(one)
				}
				if err != nil {
					return err
				}
			}
			if round >= 0 {
				fixed = append(fixed, map[string]any{"core": target, "sample": round, "ns": time.Since(started).Nanoseconds(), "calls": *fixedCalls})
			}
		}
	}
	return emit(map[string]any{"mode": "warm", "race": race, "workloads": summaries, "samples": rows, "fixed": fixed})
}

func expectStatuses(load workload, statuses map[string]int) error {
	if load.DropDec {
		if statuses["mismatch"] == 0 {
			return fmt.Errorf("%s: the negative control found no mismatch", load.Name)
		}
		return nil
	}
	if statuses["matched"] != len(load.Paths) {
		return fmt.Errorf("%s: expected every path matched, got %v", load.Name, statuses)
	}
	return nil
}
