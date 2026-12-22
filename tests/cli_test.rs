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
    Command::new(env!("CARGO_BIN_EXE_api_diff"))
        .current_dir(dir)
        .args(args)
        .output()
        .expect("run api_diff")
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
        write(dir.path(), "api_diff.toml", content);
        let output = run(dir.path(), &[OLD, NEW, "-q"]);
        assert_eq!(output.status.code(), Some(2), "{content}");
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(stderr.contains("api_diff.toml"), "{stderr}");
    }
}

#[test]
fn html_theme_comes_from_the_configuration_unless_given() {
    let dir = tempfile::tempdir().expect("tempdir");
    write(
        dir.path(),
        "api_diff.toml",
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
    assert!(html(&[]).contains("data-theme=\"light\""));
    assert!(html(&["--theme", "dark"]).contains("data-theme=\"dark\""));
}
