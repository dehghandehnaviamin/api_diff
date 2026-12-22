# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Initial release of `api_diff` CLI
- OpenAPI 3.0 support, and limited 3.1 support (YAML and JSON)
- Breaking change detection across endpoints, parameters, schemas, auth, and responses
- Compatibility score, risk level, and semantic version recommendations
- Report formats: console, JSON, Markdown, HTML, SARIF, CSV
- Premium HTML dashboard with dark/light themes, search, and filters
- Interactive terminal UI built with ratatui
- Configuration via `api_diff.toml`
- CI/CD exit codes with `--fail-on-breaking`
- Integration and benchmark test suites
- Comparison of path-level parameters, global security, `default` responses, response headers,
  and numeric formats
- Warning on stderr listing `$ref`s that could not be resolved and so were not compared

### Changed

- Shared component schemas are judged by how they are used: in requests, responses, or both
- Enum, nullable, optional-property, and `oneOf`/`anyOf` severities now depend on direction
- Security changes are `SAFE` when existing credentials still work, otherwise `BREAKING`
- Log output goes to stderr instead of stdout
- Minimum supported Rust version is 1.88, as the locked dependencies require

### Fixed

- Required fields added to a `$ref`'d request schema were reported as `SAFE`
- Stack overflow when comparing two different recursive schemas
- Infinite loop on circular `$ref`s
- Removing the whole `components` section was not detected

### Security

- Text from a specification could run as script in the HTML report
