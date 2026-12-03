package testkit

import (
	"fmt"
	"os"
	"strconv"
	"testing"
)

// ParseSeeds returns n reproducible non-zero seeds, or PROPERTY_SEEDS of them when set.
// The sequence is fixed, so raising PROPERTY_SEEDS extends the default seeds.
func ParseSeeds(n int) ([]uint32, error) {
	if text := os.Getenv(EnvSeeds); text != "" {
		count, err := strconv.Atoi(text)
		if err != nil || count < 1 {
			return nil, fmt.Errorf("testkit: %s=%q is not a positive count", EnvSeeds, text)
		}
		n = count
	}
	seeds := make([]uint32, n)
	for i := range seeds {
		seeds[i] = uint32(0x9e37 + i*0x1f1f)
	}
	return seeds, nil
}

// Seeds is ParseSeeds that fails the test.
func Seeds(t testing.TB, n int) []uint32 {
	t.Helper()
	seeds, err := ParseSeeds(n)
	if err != nil {
		t.Fatal(err)
	}
	return seeds
}
