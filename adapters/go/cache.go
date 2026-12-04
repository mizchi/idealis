package idealis

import (
	"context"

	"github.com/tetratelabs/wazero"
)

// Cache holds compiled core machine code so later Cores skip compilation, which is
// nearly all of New's cost (about 1 s, and about 17 s under -race, for the release core;
// see evals/plans/go-core.md). One Cache may back any number of Cores, concurrently.
// Closing a Core does not close its Cache; close the Cache after its Cores.
type Cache struct {
	compiled wazero.CompilationCache
}

// NewCache shares compiled code between Cores of this process.
func NewCache() *Cache { return &Cache{compiled: wazero.NewCompilationCache()} }

// NewCacheDir also writes compiled code to dir, so later processes load instead of
// compiling. Entries are keyed by the Wasm bytes and the wazero version. The dir holds
// executable code: give it the same protection as a build cache.
func NewCacheDir(dir string) (*Cache, error) {
	compiled, err := wazero.NewCompilationCacheWithDir(dir)
	if err != nil {
		return nil, err
	}
	return &Cache{compiled: compiled}, nil
}

// Close releases the in-memory compiled code. Files in a cache dir are kept.
func (cache *Cache) Close(ctx context.Context) error { return cache.compiled.Close(ctx) }

// Options configures NewWithOptions. The zero value behaves like New.
type Options struct {
	// Cache reuses compiled code across Cores and, with NewCacheDir, across processes.
	Cache *Cache
}
