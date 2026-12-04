module github.com/mizchi/idealis/evals/experiments/go-core/bench

go 1.25.0

replace github.com/mizchi/idealis/adapters/go => ../../../../adapters/go

require (
	github.com/mizchi/idealis/adapters/go v0.0.0-00010101000000-000000000000
	github.com/tetratelabs/wazero v1.12.0
)

require golang.org/x/sys v0.44.0 // indirect
