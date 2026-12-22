# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- `--fail-on <breaking|likely-breaking|warning>` sets which severity fails the run
- Either specification can be read from git as `REVISION:PATH`, such as `main:openapi.yaml`
- SARIF results point at the file and line of the change and have a rule per kind of change
- `$ref`s to other files are followed, as are references to any place inside a document
- OpenAPI 3.1: lists of types, `const`, numeric exclusive bounds, keywords next to `$ref`,
  `webhooks`, and the JSON Schema keywords that 3.0 does not have
- Callbacks are compared
- GitHub Action that compares with the target branch and comments on the pull request
- Install with `cargo binstall`, Homebrew, or the `ghcr.io/dehghandehnaviamin/api_diff` image
- Linux ARM64 binaries
- The `theme.default` and `rules.treat_likely_breaking_as_breaking` settings now work

### Changed

- `LIKELY BREAKING` changes recommend a MAJOR version instead of a MINOR one
- An `api_diff.toml` that is invalid or has unknown settings is an error; it used to be ignored
  without notice when found in the working directory
- Rust API: `Config::discover` returns a `Result`, and the theme in `ThemeConfig` and
  `OutputOptions` is a `theme::Theme`; `ParsedSpec` has other fields, the SARIF functions
  need the new specification, and `parser::parse_file` replaces the `cache` module
- Moving a specification from 3.0 to 3.1 is not reported as a change
- Linux binaries are static, so they run on any distribution

### Fixed

- `@name` in a specification no longer notifies that person when the Markdown report is posted
  on GitHub
- `allOf`, `anyOf`, and `oneOf` with a single branch are treated as the same thing
- Specifications with a `$ref` to a callback can be read
- Renaming a path parameter is reported as a rename instead of a removed and an added endpoint

## [0.1.0] - 2026-12-22

First release.

### Added

- `api_diff` CLI comparing two OpenAPI 3.0 specifications in YAML or JSON, with limited
  OpenAPI 3.1 support
- Change detection across endpoints, path-level and operation parameters, request bodies,
  responses and their headers, schemas, security, servers, and tags
- Direction-aware severities: shared schemas are judged by whether requests, responses, or
  both use them
- `$ref` resolution inside a document, with a warning on stderr for references that could not
  be resolved and so were not compared
- Compatibility score, risk level, and semantic version recommendations
- Report formats: console, JSON, Markdown, HTML, SARIF, CSV
- HTML dashboard with dark/light themes, search, and filters
- Interactive terminal UI built with ratatui
- Configuration via `api_diff.toml`
- CI/CD exit codes with `--fail-on-breaking`

### Known limitations

- OpenAPI 3.1 documents using `type` arrays, numeric `exclusiveMinimum`/`exclusiveMaximum`, or
  no `paths` are rejected, and keywords that 3.0 does not have are ignored
- The `theme.default` and `rules.treat_likely_breaking_as_breaking` settings have no effect yet
- SARIF results do not point at a file, so code scanning tools may not place them
- Renaming a path parameter is reported as a removed and an added endpoint

[Unreleased]: https://github.com/dehghandehnaviamin/api_diff/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/dehghandehnaviamin/api_diff/releases/tag/v0.1.0
