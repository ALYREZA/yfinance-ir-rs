# Contributing to yfinance-ir-rs

Thanks for considering a contribution! This guide helps you get set up and submit effective pull requests.

## Code of Conduct

Please read and follow our [Code of Conduct](CODE_OF_CONDUCT.md).

## Getting Started

### Prerequisites

- Rust (MSRV **1.91**; latest stable recommended for development)
- Cargo
- Git
- [Just](https://github.com/casey/just) command runner

### Setup

```bash
git clone <repository-url>
cd yfinance-ir-rs
```

## Development Workflow

Primary commands match the `yfinance-rs` style and are defined in the `justfile`.

### Offline tests (default for local / CI)

```bash
just test-offline
```

### Format and lint

```bash
just fmt
just lint
```

### Full offline quality check (pre-PR)

```bash
just check
```

This runs `fmt-check`, pedantic Clippy, offline tests, `--no-default-features` tests, and `cargo doc`.

### Live / fixture recording

Iranian market providers often require Iranian network egress. Use locally when available:

```bash
just test-live
just test-record
just test-full
```

Live smoke coverage lives in `tests/live.rs` (ignored by default). Prefer
`just test-offline` day to day; use `just test-live` when you have Iranian network egress.

## Commit Messages

Use [Conventional Commits](https://www.conventionalcommits.org/) for a clear history (for example `feat:`, `fix:`, `docs:`, `chore:`).

## Pull Requests

1. Create a feature branch.
2. Add tests and documentation as needed.
3. Ensure local gates pass (`just check` or at least `just fmt`, `just lint`, `just test-offline`).
4. Open a PR with a concise description and issue links.

## Project conventions

See [AGENTS.md](AGENTS.md) for architecture rules, provider constraints, and the feature roadmap. Do not invent API endpoints; extract them from the Python `yfinance-ir` reference.

## Release

- Maintainers handle releases following [Semantic Versioning](https://semver.org/).
- Update [CHANGELOG.md](CHANGELOG.md) with notable changes.

## Support

Open an issue with details, environment info, and steps to reproduce.
