# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.2.1] - 2026-12-22

### Fixed

- The GitHub Action can install api_diff on Windows runners

## [0.2.0] - 2026-12-22

First published release. Version 0.1.0 was prepared but never published, so everything is listed
here.

### Added

- `api_diff` CLI comparing two OpenAPI 3.0 or 3.1 specifications in YAML or JSON, also with each
  other: moving a specification from 3.0 to 3.1 is not reported as a change
- Change detection across endpoints, path-level and operation parameters, request bodies,
  responses and their headers, schemas, callbacks, webhooks, security, servers, and tags
- OpenAPI 3.1: lists of types, `const`, numeric exclusive bounds, keywords next to `$ref`,
  `webhooks`, and the JSON Schema keywords that 3.0 does not have
- Direction-aware severities: shared schemas are judged by whether requests, responses, or
  both use them
- `$ref`s are followed inside a document and to other files, with a warning on stderr for
  references that could not be resolved and so were not compared
- Renaming a path parameter is reported as a rename, not as a removed and an added endpoint
- Either specification can be read from git as `REVISION:PATH`, such as `main:openapi.yaml`
- Compatibility score, risk level, and semantic version recommendations
- Report formats: console, JSON, Markdown, HTML, SARIF, CSV
- `@name` in a specification does not notify that person when the Markdown report is posted on
  GitHub
- SARIF results point at the file and line of the change and have a rule per kind of change
- HTML dashboard with dark/light themes, search, and filters
- Interactive terminal UI built with ratatui
- Configuration via `api_diff.toml`: ignore rules, severity overrides, theme, and strictness
- CI/CD exit codes with `--fail-on <breaking|likely-breaking|warning>` or `--fail-on-breaking`
- GitHub Action that compares with the target branch and comments on the pull request
- Install with `cargo install`, `cargo binstall`, Homebrew, or the
  `ghcr.io/dehghandehnaviamin/api_diff` image
- Binaries for Linux (x64 and ARM64, static, so they run on any distribution), macOS, and Windows

### Known limitations

- `$dynamicRef`, `$anchor`, `$id`, and dialects set with `jsonSchemaDialect` are not resolved
- `$ref`s to URLs are not downloaded

[Unreleased]: https://github.com/dehghandehnaviamin/api_diff/compare/v0.2.1...HEAD
[0.2.1]: https://github.com/dehghandehnaviamin/api_diff/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/dehghandehnaviamin/api_diff/releases/tag/v0.2.0
