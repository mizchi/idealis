# idealis

Idealis checks properties of formal models and tests whether implementations behave as the models allow.

[日本語](README.ja.md) · [First .ideal model](docs/ideal-tutorial.md) · [Crate support](docs/crate-checklists.md) · [Contributing](CONTRIBUTING.md)

The toolkit is preparing its first alpha. APIs, supported language fragments, and the `.ideal` grammar can change during alpha development.

## Installation

To try the Rust examples before the registry release, clone the repository and use the current stable Rust toolchain. See the [contribution guide](CONTRIBUTING.md) for the full toolchain and [release guide](docs/releasing.md) for package verification.

```sh
git clone https://github.com/mizchi/idealis.git
cd idealis
```

## Quick Start

Compare two Rust implementations of a sum against a formula, save the expected observations, and replay them.

```sh
cargo run --quiet --locked --manifest-path crates/roracle/Cargo.toml --example comparison
# standalone roracle consumer checked
```

[Example source](crates/roracle/examples/comparison.rs) · [Oracle API and replay](crates/roracle/README.md) · [Define and check a state machine](docs/ideal-tutorial.md)

Run `just playground` to check TLA+ models or analyze Alloy in your browser with the [Language Playground](tools/idealis-playground/README.md).

## Components

| Component                                                                       | Use it to                                                                                      |
| ------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| [rtla](crates/rtla), [rtla-compiler](crates/rtla-compiler), [rtlc](crates/rtlc) | Parse TLA+ and TLC configuration, compile a supported finite fragment, and check its behavior. |
| [ralloy](crates/ralloy)                                                         | Analyze supported Alloy models within a finite scope.                                          |
| [rusmt](crates/rusmt)                                                           | Solve Boolean formulas and integer difference constraints in a supported SMT-LIB fragment.     |
| [roracle](crates/roracle)                                                       | Compare implementations against an independent oracle and replay recorded observations.        |
| [roracle-cli](crates/roracle-cli)                                               | Compare external programs, render saved reports and flag benchmark regressions.                |
| [roracle-ffi](crates/roracle-ffi)                                               | Check and time C, Zig and other native implementations through a small C ABI.                  |
| [Idealis Studio](tools/idealis-studio/README.md)                                | Browse models, their connections, and specification changes locally.                           |

[Detailed project overview](README.en.md) · [Language architecture](docs/language-architecture.md) · [Specification entry point](spec/README.md)

## License

[MIT](LICENSE).

## Reference projects

- [Quint Connect](https://github.com/quint-co/quint-connect) informed the use of drivers to connect specifications and implementations.
- [Why3](https://why3.org/) informed the separation of language frontends from verification backends.
