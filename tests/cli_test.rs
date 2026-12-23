//! Runs the binary, for behavior that only exists on the command line.
#![allow(clippy::expect_used)]

use std::path::Path;
use std::process::{Command, Output};

const OLD: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/examples/specs/petstore-v1.yaml"
);
const NEW: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/examples/specs/petstore-v2.yaml"
);

fn run(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_specquake"))
        .current_dir(dir)
        .args(args)
        .output()
        .expect("run specquake")
}

fn write(dir: &Path, name: &str, content: &str) {
    std::fs::write(dir.join(name), content).expect("write");
}

const LIKELY_BREAKING: [&str; 2] = [
    "servers: [{url: 'https://a.example'}]\npaths: {}\n",
    "servers: [{url: 'https://b.example'}]\npaths: {}\n",
];
const WARNING: [&str; 2] = [
    "paths: {/a: {get: {responses: {}}}}\n",
    "paths: {/a: {get: {deprecated: true, responses: {}}}}\n",
];

#[test]
fn fail_on_sets_the_severity_that_fails_the_run() {
    let dir = tempfile::tempdir().expect("tempdir");
    let code = |specs: [&str; 2], args: &[&str]| {
        for (name, body) in ["a.yaml", "b.yaml"].into_iter().zip(specs) {
            let head = "openapi: 3.0.3\ninfo: {title: T, version: '1'}\n";
            write(dir.path(), name, &format!("{head}{body}"));
        }
        let args = [&["a.yaml", "b.yaml", "-q"], args].concat();
        run(dir.path(), &args).status.code()
    };
    assert_eq!(code(LIKELY_BREAKING, &[]), Some(0));
    assert_eq!(code(LIKELY_BREAKING, &["--fail-on-breaking"]), Some(0));
    assert_eq!(code(LIKELY_BREAKING, &["--fail-on", "breaking"]), Some(0));
    assert_eq!(
        code(LIKELY_BREAKING, &["--fail-on", "likely-breaking"]),
        Some(1)
    );
    assert_eq!(code(LIKELY_BREAKING, &["--fail-on", "warning"]), Some(1));
    assert_eq!(code(WARNING, &["--fail-on", "likely-breaking"]), Some(0));
    assert_eq!(code(WARNING, &["--fail-on", "warning"]), Some(1));
    assert_eq!(code(WARNING, &["--fail-on", "nonsense"]), Some(2));
}

#[test]
fn broken_configuration_is_an_error() {
    let dir = tempfile::tempdir().expect("tempdir");
    for content in [
        "[[ignore]\n",
        "[severity_override]\nservers = \"WARNING\"\n",
        "[theme]\ndefault = \"blue\"\n",
        "[theme]\ndefualt = \"dark\"\n",
        "[rules]\ntreat_likely_breaking = true\n",
        "[[ignore]]\npath = \"a\"\nlevel = \"WARNING\"\n",
    ] {
        write(dir.path(), "specquake.toml", content);
        let output = run(dir.path(), &[OLD, NEW, "-q"]);
        assert_eq!(output.status.code(), Some(2), "{content}");
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(stderr.contains("specquake.toml"), "{stderr}");
    }
}

#[test]
fn html_theme_comes_from_the_configuration_unless_given() {
    let dir = tempfile::tempdir().expect("tempdir");
    write(
        dir.path(),
        "specquake.toml",
        "[theme]\ndefault = \"light\"\n",
    );
    let html = |args: &[&str]| {
        let args: Vec<_> = [OLD, NEW, "--html", "r.html"]
            .iter()
            .chain(args)
            .copied()
            .collect();
        assert!(run(dir.path(), &args).status.success());
        std::fs::read_to_string(dir.path().join("r.html")).expect("report")
    };
    assert!(html(&[]).contains("<html lang=\"en\" data-theme=\"light\""));
    assert!(html(&["--theme", "dark"]).contains("<html lang=\"en\" data-theme=\"dark\""));
}

#[test]
fn configuration_with_the_old_name_is_read_unless_there_is_a_new_one() {
    let dir = tempfile::tempdir().expect("tempdir");
    let theme = || {
        let output = run(dir.path(), &[OLD, NEW, "--html", "r.html"]);
        assert!(output.status.success(), "{output:?}");
        let html = std::fs::read_to_string(dir.path().join("r.html")).expect("report");
        html.contains("<html lang=\"en\" data-theme=\"light\"")
    };
    write(
        dir.path(),
        "api_diff.toml",
        "[theme]\ndefault = \"light\"\n",
    );
    assert!(theme());
    write(
        dir.path(),
        "specquake.toml",
        "[theme]\ndefault = \"dark\"\n",
    );
    assert!(!theme());
}

fn git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
        .args(args)
        .status()
        .expect("run git");
    assert!(status.success(), "git {args:?}");
}

#[test]
fn compares_with_a_git_revision_and_places_sarif_results() {
    let dir = tempfile::tempdir().expect("tempdir");
    let api = dir.path().join("api");
    std::fs::create_dir(&api).expect("mkdir");
    std::fs::copy(OLD, api.join("spec.yaml")).expect("copy");
    git(dir.path(), &["init", "-q"]);
    git(dir.path(), &["add", "."]);
    git(dir.path(), &["commit", "-q", "-m", "old"]);
    std::fs::copy(NEW, api.join("spec.yaml")).expect("copy");

    let args = ["HEAD:api/spec.yaml", "api/spec.yaml", "--sarif", "r.sarif"];
    let output = run(
        dir.path(),
        &[&args[..], &["--fail-on", "breaking"]].concat(),
    );
    assert_eq!(output.status.code(), Some(1), "{output:?}");

    let sarif = std::fs::read_to_string(dir.path().join("r.sarif")).expect("sarif");
    let sarif: serde_json::Value = serde_json::from_str(&sarif).expect("json");
    let run_result = &sarif["runs"][0];
    let result = run_result["results"]
        .as_array()
        .and_then(|all| {
            all.iter()
                .find(|r| r["ruleId"] == "parameter/parameter-became-required")
        })
        .expect("result");
    let rule = result["ruleIndex"].as_u64().expect("index") as usize;
    assert_eq!(
        run_result["tool"]["driver"]["rules"][rule]["id"],
        "parameter/parameter-became-required"
    );

    let place = &result["locations"][0]["physicalLocation"];
    assert_eq!(place["artifactLocation"]["uri"], "api/spec.yaml");
    let line = place["region"]["startLine"].as_u64().expect("line") as usize;
    let spec = std::fs::read_to_string(NEW).expect("spec");
    let line = spec.lines().nth(line - 1).expect("line");
    assert!(line.contains("name: limit"), "{line}");

    // From a subdirectory, `./` is relative to it, as in git.
    let output = run(
        &api,
        &["HEAD:./spec.yaml", "spec.yaml", "--fail-on", "breaking"],
    );
    assert_eq!(output.status.code(), Some(1), "{output:?}");

    let output = run(dir.path(), &["nope:api/spec.yaml", "api/spec.yaml"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("nope"));
}

#[test]
fn follows_files_in_a_git_revision_and_places_results_in_them() {
    let dir = tempfile::tempdir().expect("tempdir");
    let api = dir.path().join("api");
    std::fs::create_dir(&api).expect("mkdir");
    let spec = r##"openapi: 3.0.3
info: { title: T, version: "1" }
paths:
  /pets:
    get:
      responses:
        "200":
          description: ok
          content:
            application/json: { schema: { $ref: "models/pet.yaml" } }
"##;
    write(&api, "openapi.yaml", spec);
    std::fs::create_dir(api.join("models")).expect("mkdir");
    let pet = |ty: &str| format!("type: object\nproperties:\n  name:\n    type: {ty}\n");
    write(&api, "models/pet.yaml", &pet("string"));
    git(dir.path(), &["init", "-q"]);
    git(dir.path(), &["add", "."]);
    git(dir.path(), &["commit", "-q", "-m", "old"]);
    write(&api, "models/pet.yaml", &pet("integer"));

    let args = [
        "HEAD:api/openapi.yaml",
        "api/openapi.yaml",
        "--sarif",
        "r.sarif",
    ];
    let output = run(dir.path(), &args);
    assert!(output.status.success(), "{output:?}");
    let sarif = std::fs::read_to_string(dir.path().join("r.sarif")).expect("sarif");
    let sarif: serde_json::Value = serde_json::from_str(&sarif).expect("json");
    let results = sarif["runs"][0]["results"].as_array().expect("results");
    assert_eq!(results.len(), 1, "{results:?}");
    let place = &results[0]["locations"][0]["physicalLocation"];
    assert_eq!(place["artifactLocation"]["uri"], "api/models/pet.yaml");
    assert_eq!(place["region"]["startLine"], 3);
}

#[test]
fn writes_a_code_quality_report() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::create_dir(dir.path().join("api dir")).expect("mkdir");
    std::fs::copy(NEW, dir.path().join("api dir/spec.yaml")).expect("copy");
    let findings = |new: &str| {
        let output = run(dir.path(), &[OLD, new, "--code-quality", "out/r.json"]);
        assert!(output.status.success(), "{output:?}");
        let report = std::fs::read_to_string(dir.path().join("out/r.json")).expect("report");
        let report: serde_json::Value = serde_json::from_str(&report).expect("json");
        report.as_array().expect("array").clone()
    };

    let all = findings("./api dir/spec.yaml");
    let finding = all
        .iter()
        .find(|f| f["check_name"] == "parameter/parameter-became-required")
        .expect("finding");
    assert_eq!(finding["severity"], "critical");
    assert_eq!(finding["location"]["path"], "api dir/spec.yaml");
    let line = finding["location"]["lines"]["begin"]
        .as_u64()
        .expect("line");
    let spec = std::fs::read_to_string(NEW).expect("spec");
    let line = spec.lines().nth(line as usize - 1).expect("line");
    assert!(line.contains("name: limit"), "{line}");

    let fingerprints = |all: &[serde_json::Value]| {
        let all = all.iter().map(|f| f["fingerprint"].to_string());
        all.collect::<std::collections::BTreeSet<_>>()
    };
    assert_eq!(fingerprints(&all).len(), all.len(), "{all:?}");

    // GitLab recognizes a finding after its line has moved.
    let moved = format!("# comment\n{spec}");
    write(&dir.path().join("api dir"), "spec.yaml", &moved);
    assert_eq!(
        fingerprints(&findings("api dir/spec.yaml")),
        fingerprints(&all)
    );

    let unchanged = run(dir.path(), &[OLD, OLD, "--code-quality", "same.json"]);
    assert!(unchanged.status.success(), "{unchanged:?}");
    let report = std::fs::read_to_string(dir.path().join("same.json")).expect("report");
    assert_eq!(report, "[]");
}
