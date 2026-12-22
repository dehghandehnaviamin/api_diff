# Contributing to api_diff

Thank you for helping make API compatibility analysis better for everyone.

## Getting Started

```bash
git clone https://github.com/dehghandehnaviamin/api_diff.git
cd api_diff
cargo build
cargo test
cargo run -- examples/specs/petstore-v1.yaml examples/specs/petstore-v2.yaml --terminal
```

## Development Guidelines

- Target **Rust stable** (minimum supported version: 1.88)
- Run `cargo fmt` before committing
- Ensure `cargo clippy -- -D warnings` passes
- Avoid `unwrap()` in production code paths
- Add tests for behavior changes
- Keep HTML and TUI changes visually polished

## Architecture

```
cli/          → clap CLI and user-facing commands
parser/       → OpenAPI ingestion (YAML/JSON)
diff/         → change detection engine
compatibility/→ scoring, semver, rule application
rules/        → custom compatibility hooks
report/       → JSON, Markdown, HTML, SARIF, TUI
config/       → api_diff.toml
theme/        → shared severity styling
cache/        → parsed spec cache
```

## Pull Requests

1. Fork and create a feature branch
2. Add tests where appropriate
3. Update `CHANGELOG.md` under `[Unreleased]`
4. Describe visual changes with screenshots for HTML/TUI updates

## Code of Conduct

Please read and follow our [Code of Conduct](CODE_OF_CONDUCT.md).
