#!/usr/bin/env python3
"""Runs compare.sh in a git repository against a stand-in for the API of a GitLab server.

usage: test.py [COMMAND...]   (default: gitlab/compare.sh, with the specquake on the PATH)
"""

import json
import os
import pathlib
import ssl
import subprocess
import sys
import tempfile
import threading
import urllib.parse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

HERE = pathlib.Path(__file__).resolve().parent
COMMAND = sys.argv[1:] or [str(HERE / "compare.sh")]
SPECS = HERE.parent / "examples" / "specs"
OLD = (SPECS / "petstore-v1.yaml").read_text()
NEW = (SPECS / "petstore-v2.yaml").read_text()
TOKEN = "test-token"
ME = 7
NOTES = "/api/v4/projects/42/merge_requests/3/notes"


class GitLab(BaseHTTPRequestHandler):
    notes = []
    writes = []

    def answer(self, status, value):
        body = json.dumps(value).encode()
        self.send_response(status)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def handle_request(self):
        url = urllib.parse.urlsplit(self.path)
        query = dict(urllib.parse.parse_qsl(url.query))
        length = int(self.headers.get("Content-Length") or 0)
        data = json.loads(self.rfile.read(length)) if length else None
        if self.headers.get("PRIVATE-TOKEN") != TOKEN:
            return self.answer(401, {"message": "401 Unauthorized"})
        if self.command == "GET" and url.path == "/api/v4/user":
            return self.answer(200, {"id": ME})
        if self.command == "GET" and url.path == NOTES:
            size, page = int(query["per_page"]), int(query["page"])
            return self.answer(200, self.notes[(page - 1) * size : page * size])
        if self.command == "POST" and url.path == NOTES:
            self.writes.append("POST")
            note = {"id": len(self.notes) + 1, "author": {"id": ME}, "body": data["body"]}
            self.notes.append(note)
            return self.answer(201, note)
        if self.command == "PUT" and url.path.startswith(NOTES + "/"):
            self.writes.append("PUT")
            note = next(n for n in self.notes if n["id"] == int(url.path.rsplit("/", 1)[1]))
            note["body"] = data["body"]
            return self.answer(200, note)
        return self.answer(404, {"message": "404 Not Found"})

    do_GET = do_POST = do_PUT = handle_request

    def log_message(self, *_):
        pass


def serve(certificate=None):
    server = ThreadingHTTPServer(("127.0.0.1", 0), GitLab)
    if certificate:
        context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        context.load_cert_chain(certificate)
        server.socket = context.wrap_socket(server.socket, server_side=True)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    scheme = "https" if certificate else "http"
    return f"{scheme}://127.0.0.1:{server.server_port}/api/v4"


def git(*args):
    identity = ["-c", "user.name=t", "-c", "user.email=t@example.com"]
    result = subprocess.run(
        ["git", *identity, *args], check=True, capture_output=True, text=True
    )
    return result.stdout.strip()


def commit(files):
    for name, content in files.items():
        path = pathlib.Path(name)
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content)
    git("add", ".")
    git("commit", "-q", "--allow-empty", "-m", "commit")
    return git("rev-parse", "HEAD")


def run(expected_status, **variables):
    for report in pathlib.Path().glob("specquake*"):
        report.unlink()
    inherited = {k: v for k, v in os.environ.items() if not k.startswith(("CI_", "SPECQUAKE_"))}
    env = {**inherited, "SPECQUAKE_SPEC": "api/spec.yaml", **variables}
    result = subprocess.run(COMMAND, env=env, capture_output=True, text=True)
    output = result.stdout + result.stderr
    assert result.returncode == expected_status, f"exit status {result.returncode}\n{output}"
    assert TOKEN not in output, output
    return output


def findings():
    return json.loads(pathlib.Path("specquake-code-quality.json").read_text())


def main():
    git("init", "-q")
    base = commit({"README.md": "", "api/spec.yaml": OLD})
    pathlib.Path("api/spec.yaml").write_text(NEW)
    merge_request = {
        "CI_API_V4_URL": serve(),
        "CI_JOB_URL": "https://gitlab.example.com/group/project/-/jobs/1",
        "CI_MERGE_REQUEST_IID": "3",
        "CI_MERGE_REQUEST_PROJECT_ID": "42",
        "CI_MERGE_REQUEST_DIFF_BASE_SHA": base,
    }
    with_token = {**merge_request, "SPECQUAKE_TOKEN": TOKEN}
    notes, writes = GitLab.notes, GitLab.writes

    # Breaking changes fail the job, also when there is no comment.
    output = run(1, **merge_request)
    assert "[BREAKING] components.schemas.Pet.email: Property removed" in output, output
    assert "SPECQUAKE_TOKEN is not set" in output, output
    assert any(f["severity"] == "critical" for f in findings())
    assert pathlib.Path("specquake.html").stat().st_size > 0
    assert not writes
    run(0, **merge_request, SPECQUAKE_FAIL_ON="none")

    # Comments of others, even with the same marker, are left alone.
    run(1, **with_token)
    assert writes == ["POST"], writes
    marked = notes.pop()["body"]
    assert marked.startswith("<!-- specquake "), marked
    assert "Property removed" in marked and "/-/jobs/1/artifacts/browse" in marked, marked
    notes += [{"id": n, "author": {"id": 1}, "body": marked} for n in range(1, 121)]

    # One comment, which later runs find behind the first page and update.
    writes.clear()
    run(1, **with_token)
    notes += [{"id": 122, "author": {"id": ME}, "body": "something else"}]
    run(1, **with_token)
    assert writes == ["POST", "PUT"], writes
    pathlib.Path("api/spec.yaml").write_text(OLD)
    run(0, **with_token)
    assert writes == ["POST", "PUT", "PUT"], writes
    assert "Property removed" not in notes[120]["body"], notes[120]
    assert findings() == []

    # Without changes, there is no comment about another specification.
    commit({"other.yaml": OLD})
    head = git("rev-parse", "HEAD")
    other = {**with_token, "CI_MERGE_REQUEST_DIFF_BASE_SHA": head, "SPECQUAKE_SPEC": "./other.yaml"}
    run(0, **other)
    assert len(writes) == 3, writes
    # Its first change gets a comment of its own.
    pathlib.Path("other.yaml").write_text(NEW)
    run(1, **other)
    assert writes[3:] == ["POST"], writes

    # A failing API does not change the result.
    output = run(1, **{**other, "SPECQUAKE_TOKEN": "wrong"})
    assert "Could not comment" in output, output
    output = run(1, **{**other, "CI_API_V4_URL": "http://127.0.0.1:1/api/v4"})
    assert "Could not comment" in output, output

    # Long reports are cut.
    many = "".join(f"  /p{n}: {{ get: {{ responses: {{ '200': {{ description: ok }} }} }} }}\n" for n in range(900))
    info = "openapi: 3.0.3\ninfo: { title: T, version: '1' }\npaths:\n"
    long_base = commit({"long.yaml": info + many})
    pathlib.Path("long.yaml").write_text(info + "  /p0: {}\n")
    run(1, **{**other, "CI_MERGE_REQUEST_DIFF_BASE_SHA": long_base, "SPECQUAKE_SPEC": "long.yaml"})
    assert len(notes[-1]["body"].encode()) < 62000, len(notes[-1]["body"])
    assert "too long for a comment" in notes[-1]["body"]

    # A specification that is new has nothing to be compared with.
    writes.clear()
    new = {**with_token, "CI_MERGE_REQUEST_DIFF_BASE_SHA": base, "SPECQUAKE_SPEC": "long.yaml"}
    assert "nothing to compare" in run(0, **new)
    assert findings() == []

    # With merged results, the target branch as it is now counts.
    assert "[" not in run(
        0, **{**merge_request, "CI_MERGE_REQUEST_TARGET_BRANCH_SHA": git("rev-parse", "HEAD")}
    )

    # The report of the target branch, which GitLab compares the others with.
    assert "Not a merge request" in run(0)
    assert findings() == []
    # With something else to compare with, it is a real report, but what is merged does not fail.
    pathlib.Path("api/spec.yaml").write_text(NEW)
    run(0, SPECQUAKE_OLD=f"{base}:api/spec.yaml")
    assert findings()
    run(1, **merge_request, SPECQUAKE_OLD=f"{base}:api/spec.yaml")

    # Errors are not mistaken for breaking changes.
    run(2, **merge_request, SPECQUAKE_CONFIG="missing.toml")
    pathlib.Path("api/spec.yaml").write_text("nonsense")
    run(2, **merge_request)
    output = run(2, **{**merge_request, "CI_MERGE_REQUEST_DIFF_BASE_SHA": "1" * 40})
    assert "GIT_DEPTH" in output, output

    # The base is fetched if the checkout does not have it.
    origin = os.getcwd()
    commit({"api/spec.yaml": NEW})
    git("config", "uploadpack.allowAnySHA1InWant", "true")
    git("clone", "-q", "--depth=1", f"file://{origin}", "../shallow")
    os.chdir("../shallow")
    run(1, **merge_request)

    # A server whose certificate only the runner knows.
    subprocess.run(
        "openssl req -x509 -newkey rsa:2048 -nodes -days 2 -subj /CN=localhost"
        " -addext subjectAltName=IP:127.0.0.1 -keyout key.pem -out cert.pem".split(),
        check=True,
        capture_output=True,
    )
    pathlib.Path("both.pem").write_text(
        pathlib.Path("key.pem").read_text() + pathlib.Path("cert.pem").read_text()
    )
    secure = {**with_token, "CI_API_V4_URL": serve("both.pem")}
    writes.clear()
    assert "Could not comment" in run(1, **secure)
    run(1, **secure, CI_SERVER_TLS_CA_FILE=os.path.abspath("cert.pem"))
    assert writes == ["PUT"], writes


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        repository = pathlib.Path(directory).resolve() / "repository"
        repository.mkdir()
        os.chdir(repository)
        try:
            main()
        finally:
            os.chdir("/")
    print("ok")
