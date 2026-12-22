

# ◆ api_diff

Professional API compatibility analyzer for OpenAPI specifications   
*Know if your API change is safe — before it ships.*



[Features](#features) • [Quick Start](#quick-start) • [Reports](#reports) • [CI/CD](#cicd) • [Architecture](#architecture) • [Roadmap](#roadmap)

---

**api_diff** compares two OpenAPI 3.0 specifications (3.1 support is [limited](#openapi-31-support)) and answers the questions backend teams ask every day:

- Is this API change safe?
- Will existing clients break?
- What changed?
- What version should be released?
- Can this be merged?

Built in Rust for speed, with a **premium HTML dashboard** and an **interactive terminal UI** that feel like tools you actually want to use.

## Features


| Capability                  | Description                                                                           |
| --------------------------- | ------------------------------------------------------------------------------------- |
| **Change detection**        | Endpoints, methods, parameters, request/response bodies, schemas, auth, servers, tags |
| **OpenAPI versions**        | 3.0; 3.1 with [limitations](#openapi-31-support)                                      |
| **Schema `$ref` handling**  | `$ref` resolution and deep schema diffing                                             |
| **Severity classification** | `BREAKING` · `LIKELY BREAKING` · `WARNING` · `SAFE` · `INFORMATION`                   |
| **Semantic versioning**     | Automatic `PATCH` / `MINOR` / `MAJOR` recommendation with explanation                 |
| **Compatibility score**     | 0–100 score with risk level and confidence                                            |
| **Reports**                 | Console, JSON, Markdown, HTML, SARIF, CSV                                             |
| **Terminal UI**             | ratatui-powered interface with search, filters, diff viewer, vim keys                 |
| **HTML dashboard**          | Dark/light themes, charts, side-by-side diffs, search & filters                       |
| **CI/CD ready**             | Exit codes, SARIF, GitHub Actions / GitLab / Azure DevOps examples                    |
| **Configuration**           | `api_diff.toml` for ignore rules and severity overrides                               |




## Quick Start



### Install

```bash
cargo install api_diff
# or
git clone https://github.com/dehghandehnaviamin/api_diff.git && cd api_diff && cargo install --path .
```

Prebuilt binaries for Linux, macOS, and Windows are on the
[releases page](https://github.com/dehghandehnaviamin/api_diff/releases).



### Compare specs

```bash
api_diff old.yaml new.yaml
api_diff old.json new.json --fail-on-breaking
api_diff old.yaml new.yaml --html report.html
api_diff old.yaml new.yaml --terminal
```



### Example output

```
  ◆ api_diff — Pet Store API → Pet Store API

  Compatibility: 10/100  │  Risk: Critical  │  Version: MAJOR
  Changes: 10 total (3 breaking, 3 warnings)

  ✕ [BREAKING] components.schemas.Pet.email — Property removed
  ✕ [BREAKING] /pets [GET] parameter query.limit — Parameter became required
  ...
```



## Reports

```bash
# Premium HTML dashboard (dark theme default)
api_diff old.yaml new.yaml --html report.html

# Machine-readable outputs
api_diff old.yaml new.yaml --json report.json
api_diff old.yaml new.yaml --markdown report.md
api_diff old.yaml new.yaml --sarif report.sarif
api_diff old.yaml new.yaml --csv report.csv

# Interactive terminal UI
api_diff old.yaml new.yaml --terminal
```



### HTML Report

The HTML report is designed to feel like a modern developer dashboard — think Linear, Vercel, or Stripe:

- Executive summary with compatibility score ring
- Severity charts and change timeline
- Expandable change cards with side-by-side diffs
- Search, filters, collapse/expand all
- Dark & light mode toggle
- Print-friendly layout



### Terminal UI

Keyboard-driven interface inspired by Lazygit and K9s:


| Key         | Action          |
| ----------- | --------------- |
| `j` / `k`   | Navigate        |
| `/`         | Search          |
| `f`         | Cycle filters   |
| `1` `2` `3` | Switch tabs     |
| `Ctrl+P`    | Command palette |
| `?`         | Help            |
| `q`         | Quit            |




## CI/CD



### Fail on breaking changes

```bash
api_diff baseline.yaml pr.yaml --fail-on-breaking
# Exit code 1 if breaking changes exist
```



### GitHub Actions

```yaml
name: API Compatibility
on: [pull_request]
jobs:
  api-diff:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - name: Install api_diff
        run: cargo install api_diff --locked
      - name: Compare OpenAPI specs
        run: |
          api_diff openapi/main.yaml openapi/head.yaml \
            --sarif api-diff.sarif \
            --fail-on-breaking
      - name: Upload SARIF
        uses: github/codeql-action/upload-sarif@v3
        with:
          sarif_file: api-diff.sarif
```

See `[.github/workflows/ci.yml](.github/workflows/ci.yml)` for the full pipeline.

## Configuration

Create `api_diff.toml` in your project root:

```toml
[[ignore]]
path = "info.version"
severity = "INFORMATION"

[severity_overrides]
"servers" = "WARNING"

[theme]
default = "dark"
```



## OpenAPI 3.1 support

3.1 documents are read with 3.0 rules, so they work as long as they stay close to 3.0:

- **Rejected with an error:** `type` arrays such as `["string", "null"]`, numeric
  `exclusiveMinimum` / `exclusiveMaximum`, and documents without `paths`.
- **Ignored, so changes to them are not reported:** `webhooks` and JSON Schema keywords that
  3.0 does not have, such as `const`, `$defs`, `prefixItems`, and `if` / `then` / `else`.

External `$ref`s (other files or URLs) are not followed in any version. They are listed in a
warning; bundle the specification into one file to compare them.

Building from source needs Rust 1.88 or newer.



## Architecture

```
┌─────────────┐     ┌─────────────┐     ┌──────────────────┐
│   CLI/TUI   │────▶│   Parser    │────▶│  Diff Engine     │
└─────────────┘     └─────────────┘     └────────┬─────────┘
       │                                         │
       │              ┌──────────────────────────┼──────────────────────────┐
       │              ▼                          ▼                          ▼
       │     ┌────────────────┐        ┌─────────────────┐        ┌─────────────────┐
       └────▶│ Report Layer   │        │ Compatibility   │        │ Rules / Config  │
             │ HTML·JSON·SARIF│        │ Score · Semver  │        │ api_diff.toml   │
             └────────────────┘        └─────────────────┘        └─────────────────┘
```

Clean architecture modules:


| Module           | Responsibility                      |
| ---------------- | ----------------------------------- |
| `cli/`           | Command-line interface              |
| `parser/`        | OpenAPI parsing                     |
| `diff/`          | Change detection                    |
| `compatibility/` | Scoring and version recommendations |
| `report/`        | All output formats + TUI            |
| `config/`        | User configuration                  |
| `theme/`         | Shared visual styling               |




## Examples

Example specifications are in `[examples/specs/](examples/specs/)`:

```bash
api_diff examples/specs/petstore-v1.yaml examples/specs/petstore-v2.yaml --html report.html
open report.html
```



## Roadmap

- [ ] OpenAPI 3.1 JSON Schema dialect full support
- [X] `$ref` resolution and deep schema diffing
- [ ] Endpoint rename detection (heuristic)
- [ ] GitHub PR comment integration
- [ ] WASM playground
- [ ] VS Code extension



## Contributing

Contributions are welcome! See [CONTRIBUTING.md](CONTRIBUTING.md).

```bash
cargo test
cargo clippy -- -D warnings
cargo bench
```



## License

MIT — see [LICENSE](LICENSE).