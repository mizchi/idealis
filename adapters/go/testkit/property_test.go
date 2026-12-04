package testkit_test

import (
	"context"
	"strings"
	"testing"

	idealis "github.com/mizchi/idealis/adapters/go"
	"github.com/mizchi/idealis/adapters/go/testkit"
)

func TestPropertyPassesCorrectImplementation(t *testing.T) {
	cli := testkit.RequireCLI(t, repoCLI)
	s := suite(t, "counter")
	result, err := cli.Property(context.Background(), s, counter(false), testkit.PropertyOptions{Seed: 7, Cases: 16, MaxLength: 8})
	if err != nil {
		t.Fatal(err)
	}
	if result.Status != "passed" || result.Counterexample != nil {
		t.Fatalf("result %+v", result)
	}
}

func TestPropertyShrinksCounterexample(t *testing.T) {
	cli := testkit.RequireCLI(t, repoCLI)
	s := suite(t, "counter")
	for _, seed := range testkit.Seeds(t, 2) {
		result, err := cli.Property(context.Background(), s, counter(true), testkit.PropertyOptions{Seed: seed, Cases: 32, MinLength: 4, MaxLength: 12})
		if err != nil {
			t.Fatal(err)
		}
		if result.Status != "failed" || result.Counterexample == nil {
			t.Fatalf("seed %d: %+v", seed, result)
		}
		if got := testkit.Describe(result.Counterexample.Values()); got != "inc → dec" {
			t.Fatalf("seed %d: not shrunk below the generation minimum: %s", seed, got)
		}
		if result.Signature != "dec" {
			t.Fatalf("signature %q", result.Signature)
		}
		text := testkit.FormatCounterexample(result)
		if !strings.Contains(text, "inc → dec") || !strings.Contains(text, "seed=") {
			t.Fatalf("format %s", text)
		}
		replayed, err := s.Check(context.Background(), counter(true)(), result.Counterexample.Values())
		if err != nil || replayed.Status != "mismatch" {
			t.Fatalf("replay %+v %v", replayed, err)
		}
	}
}

func TestPropertyAllowExcludesActions(t *testing.T) {
	cli := testkit.RequireCLI(t, repoCLI)
	s := suite(t, "counter")
	result, err := cli.Property(context.Background(), s, counter(true), testkit.PropertyOptions{
		Seed: 11, Cases: 16, MaxLength: 8,
		Allow: func(action idealis.Value) bool { name, _ := testkit.StringOf(action); return name != "dec" },
	})
	if err != nil {
		t.Fatal(err)
	}
	if result.Status != "passed" {
		t.Fatalf("dec was generated: %+v", result)
	}
}
