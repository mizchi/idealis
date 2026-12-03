// Package testkit holds the reusable scaffolding for checking a Go implementation
// against a finite idealis model: locating the Core, loading artifacts, edge-cover and
// seeded random-walk paths, property runs through idealis-cli, concurrent history
// recording and a cooperative scheduler.
//
// The semantics of checking stay in the Wasm core. This package only generates
// action sequences, drives fresh Drivers and formats results.
package testkit
