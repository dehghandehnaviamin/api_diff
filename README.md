# api_diff: OpenAPI diff and breaking change detection

**api_diff** is an OpenAPI diff tool that finds breaking changes between two OpenAPI 3.0 or 3.1
specifications, on the command line, [on pull requests](#github-actions), and
[on GitLab merge requests](#gitlab-cicd).
*Know if your API change is safe — before it ships.*

[Features](#features) • [Quick Start](#quick-start) • [Reports](#reports) • [CI/CD](#cicd) • [Architecture](#architecture) • [Roadmap](#roadmap)

![HTML report of an OpenAPI diff with the compatibility score, risk level, and recommended version](assets/html-report.png)

It answers the questions backend teams ask every day:

- Is this API change safe?
- Will existing clients break?
- What changed?
- What version should be released?
- Can this be merged?

Built in Rust for speed, with a **premium HTML dashboard** and an **interactive terminal UI** that feel like tools you actually want to use.

## Features


| Capability                  | Description                                                                           |
| --------------------------- | ------------------------------------------------------------------------------------- |
| **Change detection**        | Endpoints, parameters, bodies, headers, schemas, auth, servers, callbacks, webhooks   |
| **OpenAPI versions**        | 3.0 and [3.1](#openapi-31-support), also compared with each other                     |
| **Schema `$ref` handling**  | Deep schema diffing across `$ref`s, also to [other files](#specifications-in-several-files) |
| **Direction-aware**         | Judges shared schemas by [how they are used](#how-severity-is-decided)                |
| **Severity classification** | `BREAKING` · `LIKELY BREAKING` · `WARNING` · `SAFE` · `INFORMATION`                   |
| **Semantic versioning**     | Automatic `PATCH` / `MINOR` / `MAJOR` recommendation with explanation                 |
| **Compatibility score**     | 0–100 score with risk level and confidence                                            |
| **Reports**                 | Console, JSON, Markdown, HTML, SARIF, GitLab Code Quality, CSV                        |
| **Terminal UI**             | ratatui-powered interface with search, filters, diff viewer, vim keys                 |
| **HTML dashboard**          | Dark/light themes, charts, side-by-side diffs, search & filters                       |
| **CI/CD ready**             | GitHub Action, GitLab template, exit codes, git revisions, Azure DevOps example       |
| **Configuration**           | `api_diff.toml` for ignore rules and severity overrides                               |




## Why I use it instead of other tools

I ran api_diff and a widely used alternative on the same public specifications. These are my reasons:

- **It is fast enough to run on every change.** Two versions of the Stripe API take 0.4 seconds
  instead of 33, and all the large APIs I tried need between a quarter and half of the memory. See
  [Performance](#performance).
- **I can read the whole report.** A change to a shared schema is reported once, not at every place
  that uses it. For Stripe that is 397 changes instead of more than 66,000.
- **Moving to OpenAPI 3.1 does not raise false alarms.** Between the 3.0 and the 3.1 specification that
  GitHub publishes for the same API, api_diff finds no breaking changes. The alternative reports more
  than 14,000.
- **I can trust what it calls breaking.** Of 128 small changes with a known answer, it judged 127
  correctly, and the alternative 117. I wrote these cases for this project and improved api_diff with
  some of them, so try it on your own specifications too.
- **It tells me what to do next**: which version to release, and whether the pull request can be merged.



## Quick Start



### Install

```bash
cargo install api_diff
```

This builds from source and needs Rust 1.88 or newer. There are also ways that do not build
anything:

```bash
cargo binstall api_diff
```

```bash
brew tap dehghandehnaviamin/api_diff https://github.com/dehghandehnaviamin/api_diff
brew install dehghandehnaviamin/api_diff/api_diff
```

```bash
docker run --rm -v "$PWD:/work" ghcr.io/dehghandehnaviamin/api_diff old.yaml new.yaml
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

Either side can also be read from git as `REVISION:PATH`, without checking anything out:

```bash
api_diff main:openapi.yaml openapi.yaml         # what did I change since main?
api_diff v1.0.0:openapi.yaml v2.0.0:openapi.yaml
```

As in git, the path starts at the root of the repository; use `main:./openapi.yaml` for the
current directory.



### Example output

```
  ◆ api_diff — Pet Store API → Pet Store API

  Compatibility: 10/100  │  Risk: Critical  │  Version: MAJOR
  Changes: 10 total (3 breaking, 3 warnings)

  ✕ [BREAKING] components.schemas.Pet.email — Property removed
  ✕ [BREAKING] /pets [GET] parameter query.limit — Parameter became required
  ...
```



## How severity is decided

The same edit can be harmless in a response and breaking in a request. `api_diff` works out
where each shared schema is used, following nested `$ref`s, and reports the most severe result:

| Change                          | In a request      | In a response     |
| ------------------------------- | ----------------- | ----------------- |
| Required property added         | `BREAKING`        | `SAFE`            |
| Property removed                | `SAFE` *          | `BREAKING`        |
| Property becomes optional       | `SAFE`            | `BREAKING`        |
| Value becomes nullable          | `SAFE`            | `BREAKING`        |
| Enum value removed              | `BREAKING`        | `SAFE`            |
| Enum value added                | `SAFE`            | `LIKELY BREAKING` |
| `integer` becomes `number`      | `SAFE`            | `BREAKING`        |
| Limit such as `maxLength` lowered | `LIKELY BREAKING` | `SAFE`          |
| Limit such as `maxLength` raised | `SAFE`           | `LIKELY BREAKING` |
| `additionalProperties: false` added | `BREAKING`    | `SAFE`            |
| Media type removed              | `BREAKING`        | `BREAKING`        |

\* `BREAKING` when the new schema sets `additionalProperties: false`.

Renaming a component schema is a `WARNING`, as only the names in generated clients change. What the
schema contains is compared wherever it is used.

A schema that no operation uses is checked in both directions. In callbacks and webhooks, the server
sends the request and the client the response, so there the columns are swapped.



## Reports

```bash
# Premium HTML dashboard (dark theme default)
api_diff old.yaml new.yaml --html report.html

# Machine-readable outputs
api_diff old.yaml new.yaml --json report.json
api_diff old.yaml new.yaml --markdown report.md
api_diff old.yaml new.yaml --sarif report.sarif
api_diff old.yaml new.yaml --code-quality report.json  # for GitLab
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

The report is a single file. When opened online it loads its fonts from Google Fonts; offline
it uses system fonts.



### Terminal UI

Keyboard-driven interface inspired by Lazygit and K9s:

![Browsing breaking changes between two OpenAPI specifications in the terminal](assets/terminal-ui.gif)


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
api_diff baseline.yaml pr.yaml --fail-on breaking         # or --fail-on-breaking
api_diff baseline.yaml pr.yaml --fail-on likely-breaking  # also fails on LIKELY BREAKING
api_diff baseline.yaml pr.yaml --fail-on warning          # also fails on WARNING
```

| Exit code | Meaning                                                                   |
| --------- | ------------------------------------------------------------------------- |
| `0`       | Compared successfully                                                     |
| `1`       | Changes of the `--fail-on` severity or worse were found                   |
| `2`       | Error, such as a missing file, an invalid specification, or a bad option  |

Without `--fail-on`, changes never fail the run. To change the verdict for a single path, use
[`severity_overrides`](#configuration).



### GitHub Actions

The action detects breaking changes in pull requests: it compares a specification with the target
branch, comments the result, and fails when there are breaking changes:

```yaml
name: API Compatibility
on: [pull_request]
permissions:
  contents: read
  pull-requests: write # for the comment
concurrency: # so that an older run cannot overwrite the comment of a newer one
  group: api-diff-${{ github.ref }}
  cancel-in-progress: true
jobs:
  api-diff:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: dehghandehnaviamin/api_diff@v0.4.0
        with:
          spec: openapi.yaml
```

| Input          | Default                         | Meaning                                                             |
| -------------- | ------------------------------- | ------------------------------------------------------------------- |
| `spec`         | required                        | Path of the specification                                           |
| `old`          | `spec` on the target branch     | What to compare with: a file, or `REVISION:PATH`                    |
| `fail-on`      | `breaking`                      | `breaking`, `likely-breaking`, `warning`, or `none`                 |
| `config`       | `api_diff.toml`, if it exists   | Path of the configuration file                                      |
| `comment`      | `true`                          | Keep one comment on the pull request up to date                     |
| `sarif`        |                                 | Also write a SARIF report to this path                              |
| `version`      | the version of the action       | Release to use, or `installed` for the `api_diff` on the `PATH`     |
| `github-token` | the token of the job            | Token for the comment                                               |

Its outputs are `score`, `version-bump` and `breaking`. The full report is also on the summary page
of the run, which is where to find it for pull requests from forks: their token cannot comment.

To show changes on the lines of the specification, upload the SARIF report. This needs the
`security-events: write` permission:

```yaml
      - uses: dehghandehnaviamin/api_diff@v0.4.0
        with:
          spec: openapi.yaml
          sarif: api_diff.sarif
      - uses: github/codeql-action/upload-sarif@v3
        if: always()
        with:
          sarif_file: api_diff.sarif
          category: api_diff
```

SARIF results point at the line in the new specification, or at the closest parent when
something was removed. Run `api_diff` from the root of the repository so that the file names
match.



### GitLab CI/CD

The template does the same in merge requests, on gitlab.com and on self-hosted servers. It needs
GitLab 17 or newer:

```yaml
include:
  - remote: https://raw.githubusercontent.com/dehghandehnaviamin/api_diff/v0.4.0/gitlab/template.yml
    inputs:
      spec: openapi.yaml
```

| Input      | Default                       | Meaning                                                                |
| ---------- | ----------------------------- | ---------------------------------------------------------------------- |
| `spec`     | required                      | Path of the specification                                              |
| `old`      | `spec` on the target branch   | What to compare with: a file, or `REVISION:PATH`                       |
| `fail-on`  | `breaking`                    | `breaking`, `likely-breaking`, `warning`, or `none`                    |
| `config`   | `api_diff.toml`, if it exists | Path of the configuration file                                         |
| `job-name` | `api-compatibility`           | To check several specifications, include the template once for each     |
| `stage`    | `test`                        | Stage of the job                                                       |
| `image`    | the image of this version     | Image to use, such as a [copy on your own server](#self-hosted-gitlab) |

The merge request links to the HTML report and lists the changes under Code Quality. GitLab shows
that list once the job has also run on the default branch, because it compares the two.

#### Comment on the merge request

GitLab does not let jobs write comments with their own token. To get one comment that later runs
update, add an access token as a CI/CD variable:

1. Create a project access token with the role *Reporter* and the scope `api`. On gitlab.com this
   needs a paid plan; without one, use a personal access token of an account made for this.
2. Add it under *Settings > CI/CD > Variables* as `API_DIFF_TOKEN`. Make it masked, but not
   protected, because jobs of unprotected branches do not get protected variables.

Everyone who can push a branch can read such a variable in a job, so do not use the token of an
account that can do more.

#### Self-hosted GitLab

The template uses the address and the certificate of the server that runs it, so there is nothing to
set up as long as the server can reach GitHub and the runners can reach `ghcr.io`. Otherwise:

- Copy [`gitlab/template.yml`](gitlab/template.yml) to a project on your server and include it from
  there with `project` and `file`, or `local`, instead of `remote`.
- Copy the image to a registry that the runners can reach, and pass its name as `image`:

  ```bash
  docker pull --platform linux/amd64 ghcr.io/dehghandehnaviamin/api_diff:0.4.0
  docker tag ghcr.io/dehghandehnaviamin/api_diff:0.4.0 registry.example.com/tools/api_diff:0.4.0
  docker push registry.example.com/tools/api_diff:0.4.0
  ```

- Runners with the shell executor do not use images. Install `api_diff`, `git`, `curl`, and `jq` on
  them, and [`gitlab/compare.sh`](gitlab/compare.sh) as `api_diff_gitlab`.

For GitLab versions before 17, copy the job from
[`examples/ci/gitlab-ci.yml`](examples/ci/gitlab-ci.yml).



### Other CI systems

Examples for Azure DevOps and Jenkins are in [examples/ci/](examples/ci/).

## Configuration

Create `api_diff.toml` in your project root:

```toml
[[ignore]]
path = "info.version"
severity = "INFORMATION"

[severity_overrides]
"servers" = "WARNING"

[theme]
default = "light"

[rules]
treat_likely_breaking_as_breaking = true
```

- `[[ignore]]` matches any change whose path contains `path` or matches it as a regular
  expression. With `severity`, only changes of that severity match. Ignored changes stay in the
  report as `INFORMATION` and do not affect the score or exit code.
- `[severity_overrides]` needs the exact path shown in the report.

- `theme.default` is the theme of the HTML report, `dark` or `light`. `--theme` takes precedence.
- `treat_likely_breaking_as_breaking` reports every `LIKELY BREAKING` change as `BREAKING`,
  except on paths that have a severity override.

A configuration file that cannot be read, or that has unknown settings, is an error.



## OpenAPI 3.1 support

The two versions can be compared with each other. What is only written differently, such as
`type: [string, "null"]` instead of `nullable: true`, is not a change, so api_diff shows what else
happened when you move a specification to 3.1.

What only 3.1 has is compared too:

- Lists of types, `const`, and numeric `exclusiveMinimum` / `exclusiveMaximum`
- `prefixItems`, `contains`, `patternProperties`, `propertyNames`, `unevaluated*`, `dependent*`,
  `if` / `then` / `else`, and `$defs`
- Keywords next to a `$ref`, which 3.0 ignores
- `webhooks`, judged as data that clients receive, like [callbacks](#how-severity-is-decided)

`$dynamicRef`, `$anchor`, `$id`, and other dialects set with `jsonSchemaDialect` are not resolved.

## Specifications in several files

`$ref`s to other files are followed, also when the specification is read from git, where they are
read from the same revision. There is no need to bundle anything.

- Schemas from other files appear in reports under their short name, such as
  `components.schemas.Pet` for `models.yaml#/Pet`, or under their full location if two have the
  same name.
- Files have to be in the directory of the specification or below the working directory. This
  keeps a specification from someone else from pulling other files on your machine into a report.
- URLs are not downloaded. References that could not be followed are listed in a warning.



## Performance

Median time and peak memory to compare two real versions of large APIs, next to a widely used
open-source tool for the same job (December 2026, Apple M1 with 8 GB of memory):

| Specification             | Size of both | api_diff       | Other tool      |
| ------------------------- | ------------ | -------------- | --------------- |
| Twilio, JSON              | 4 MB         | 0.09 s, 49 MB  | 0.23 s, 103 MB  |
| Kubernetes core v1, JSON  | 4 MB         | 0.2 s, 50 MB   | 5.0 s, 183 MB   |
| Stripe, JSON              | 16 MB        | 0.4 s, 194 MB  | 33 s, 791 MB    |
| Stripe, YAML              | 13 MB        | 0.6 s, 205 MB  | 31 s, 787 MB    |
| GitHub, OpenAPI 3.0       | 26 MB        | 0.9 s, 326 MB  | 2.5 s, 1026 MB  |
| GitHub, OpenAPI 3.1       | 26 MB        | 1.0 s, 334 MB  | 2.7 s, 1014 MB  |

[`benches/real_specs.py`](benches/real_specs.py) downloads the same versions and measures this on
your machine. To compare with other tools, add `--with "other-tool {old} {new}"`.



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

Example specifications are in [examples/specs/](examples/specs/):

```bash
api_diff examples/specs/petstore-v1.yaml examples/specs/petstore-v2.yaml --html report.html
open report.html
```



## Roadmap

- [X] OpenAPI 3.1 JSON Schema keywords and webhooks
- [X] `$ref` resolution and deep schema diffing
- [X] Path parameter rename detection
- [ ] Endpoint rename detection (heuristic)
- [X] GitHub Action with pull request comments
- [X] GitLab template with merge request comments
- [ ] WASM playground
- [ ] VS Code extension



## Contributing

Contributions are welcome! See [CONTRIBUTING.md](CONTRIBUTING.md).

```bash
cargo test
cargo clippy -- -D warnings
cargo bench
python3 benches/real_specs.py   # large public specifications
```



## License

MIT — see [LICENSE](LICENSE).