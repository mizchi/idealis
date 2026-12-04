package testkit_test

import (
	"context"
	"testing"

	"github.com/mizchi/idealis/adapters/go/testkit"
)

func TestStringDriverRejectsNonStringActions(t *testing.T) {
	driver := coin("heads")()
	if _, err := driver.Step(context.Background(), values(t, 1)[0]); err == nil {
		t.Fatal("integer action accepted")
	}
	observation, err := driver.Step(context.Background(), values(t, "flip")[0])
	if err != nil {
		t.Fatal(err)
	}
	if got, _ := testkit.StringOf(observation); got != "heads" {
		t.Fatalf("observation %s", observation)
	}
}
