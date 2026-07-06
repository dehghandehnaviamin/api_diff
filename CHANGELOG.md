# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Initial release of `api_diff` CLI
- OpenAPI 3.0 and 3.1 support (YAML and JSON)
- Breaking change detection across endpoints, parameters, schemas, auth, and responses
- Compatibility score, risk level, and semantic version recommendations
- Report formats: console, JSON, Markdown, HTML, SARIF, CSV
- Premium HTML dashboard with dark/light themes, search, and filters
- Interactive terminal UI built with ratatui
- Configuration via `api_diff.toml`
- CI/CD exit codes with `--fail-on-breaking`
- Integration and benchmark test suites
