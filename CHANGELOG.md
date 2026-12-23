# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.5.0] - 2026-12-23

api_diff is now called **specquake**. The options, the reports, and the results are the same.

### Changed

- The command, the crate, the container image, the Homebrew formula, and the release files are named
  `specquake`
- The configuration file is `specquake.toml`. `api_diff.toml` still works
- The action is `dehghandehnaviamin/specquake`. GitHub does not redirect workflows that use the old
  name, so they have to be changed
- In GitLab, the variables start with `SPECQUAKE_`, such as `SPECQUAKE_TOKEN`, and the job writes
  `specquake.html` and `specquake.md`
- The first run on an open pull request writes a new comment instead of updating the one of api_diff

## [0.4.0] - 2026-12-23

### Added

- GitLab CI/CD template (`gitlab/template.yml`) that compares a specification in merge requests,
  on gitlab.com and on self-hosted servers
- `--code-quality` writes a report that GitLab shows in merge requests
- The container image has `api_diff_gitlab`, which the template runs. With an access token, it keeps
  one comment on the merge request up to date

### Changed

- The GitLab example uses the container image instead of building api_diff in every pipeline

## [0.3.0] - 2026-12-23

Some changes are judged differently than before, so a pipeline with `--fail-on` can have another
result for the same specifications.

### Added

- A changed `style` or `explode` of a list or object parameter is reported as breaking
- Changed values of maps (`additionalProperties` with a schema) are compared like other schemas,
  also in responses, where they were not reported at all
- `benches/real_specs.py` measures the speed with the specifications of large public APIs

### Changed

- Replacing `integer` by `number`, or a type by any type, is safe in requests, and the other way
  around in responses
- Removing a media type is breaking, unless a range such as `image/*` still accepts it in requests
- `additionalProperties: false` is breaking in requests; limiting other properties to a schema is
  likely breaking
- Limits such as `maxLength`, `pattern`, and `uniqueItems` are likely breaking when a request gets
  stricter or a response less strict, and safe the other way around
- Removing or renaming a component schema is a warning, as its contents are compared wherever it
  is used
- `oneOf` replaced by `anyOf` is a warning, and the branches are compared
- When a range replaces a media type in a request, the content is compared with that of the range

### Fixed

- Moving from 3.0 to 3.1 no longer reports changes for references to nullable schemas, unions of
  plain types, and types that repeat what the branches next to them say
- Whether null is allowed is judged for a composition as a whole, not for each branch
- Upper and lower case in the names of media types makes no difference
- Schemas that allow anything are no longer reported as a limit in `additionalProperties`,
  `patternProperties`, and `dependentSchemas`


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

[Unreleased]: https://github.com/dehghandehnaviamin/specquake/compare/v0.5.0...HEAD
[0.5.0]: https://github.com/dehghandehnaviamin/specquake/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/dehghandehnaviamin/specquake/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/dehghandehnaviamin/specquake/compare/v0.2.1...v0.3.0
[0.2.1]: https://github.com/dehghandehnaviamin/specquake/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/dehghandehnaviamin/specquake/releases/tag/v0.2.0
