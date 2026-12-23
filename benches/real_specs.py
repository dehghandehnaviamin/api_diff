#!/usr/bin/env python3
"""Times specquake on the public specifications of large APIs, optionally next to other tools.

    cargo build --release
    python3 benches/real_specs.py
    python3 benches/real_specs.py --with "other-tool {old} {new}" --runs 5

The specifications (about 80 MB) are downloaded once, to target/bench-specs. Every tool runs in
turn, after one round that does not count. Needs Python 3.9 on Linux or macOS.
"""

import argparse
import os
import shlex
import statistics
import subprocess
import sys
import time
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
RAW = "https://raw.githubusercontent.com"
GITHUB = f"{RAW}/github/rest-api-description"
GITHUB_OLD = "b6076e02410fb15727f4917c7a1dee925e3a2405"
GITHUB_NEW = "f95a79452bdf3101fda195f9f088f469158c705a"
TWILIO = "spec/json/twilio_api_v2010.json"
KUBERNETES = "api/openapi-spec/v3/api__v1_openapi.json"
# Pinned, so that results can be compared.
SPECS = {
    "twilio": [f"{RAW}/twilio/twilio-oai/{v}/{TWILIO}" for v in ("2.3.0", "2.13.0")],
    "kubernetes": [f"{RAW}/kubernetes/kubernetes/{v}/{KUBERNETES}" for v in ("v1.25.0", "v1.32.0")],
    "stripe": [f"{RAW}/stripe/openapi/{v}/openapi/spec3.json" for v in ("v2509", "v2608")],
    "stripe-yaml": [f"{RAW}/stripe/openapi/{v}/openapi/spec3.yaml" for v in ("v2509", "v2608")],
    "github": [f"{GITHUB}/{v}/descriptions/api.github.com/api.github.com.json" for v in (GITHUB_OLD, GITHUB_NEW)],
    "github-3.1": [f"{GITHUB}/{v}/descriptions-next/api.github.com/api.github.com.json" for v in (GITHUB_OLD, GITHUB_NEW)],
}


def download(name, side, url):
    file = ROOT / "target/bench-specs" / f"{name}-{side}{Path(url).suffix}"
    if not file.exists():
        print(f"downloading {url}", file=sys.stderr)
        file.parent.mkdir(parents=True, exist_ok=True)
        # Another run may be downloading the same file.
        partial = file.with_suffix(f".{os.getpid()}.partial")
        urllib.request.urlretrieve(url, partial)
        partial.rename(file)
    return file


def measure(command):
    """Seconds and peak memory in MB."""
    start = time.perf_counter()
    process = subprocess.Popen(command, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    errors = process.stderr.read()
    _, status, usage = os.wait4(process.pid, 0)
    seconds = time.perf_counter() - start
    process.returncode = os.waitstatus_to_exitcode(status)
    # 1 is how such tools report breaking changes.
    if process.returncode not in (0, 1):
        sys.exit(f"{shlex.join(command)} failed:\n{errors.decode(errors='replace')}")
    return seconds, usage.ru_maxrss / (2**20 if sys.platform == "darwin" else 2**10)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("specs", nargs="*", metavar="SPEC", help=f"some of: {', '.join(SPECS)}")
    parser.add_argument("--runs", type=int, default=10)
    parser.add_argument("--with", dest="others", action="append", default=[], metavar="COMMAND")
    options = parser.parse_args()
    unknown = set(options.specs) - set(SPECS)
    if unknown or options.runs < 1:
        parser.error(f"unknown specification: {', '.join(unknown)}" if unknown else "--runs has to be positive")

    commands = [f"{shlex.quote(str(ROOT / 'target/release/specquake'))} {{old}} {{new}}", *options.others]
    print(f"{'specification':14} {'median':>9} {'fastest':>9} {'slowest':>9} {'memory':>8}  tool")
    for name in options.specs or SPECS:
        old, new = (download(name, side, url) for side, url in zip(("old", "new"), SPECS[name]))
        results = [[] for _ in commands]
        for run in range(options.runs + 1):
            for command, result in zip(commands, results):
                words = [word.format(old=old, new=new) for word in shlex.split(command)]
                measured = measure(words)
                if run > 0:
                    result.append(measured)
        for command, result in zip(commands, results):
            seconds = [run[0] for run in result]
            times = [f"{value * 1000:6.0f} ms" for value in (statistics.median(seconds), min(seconds), max(seconds))]
            memory = statistics.median(run[1] for run in result)
            tool = " ".join(Path(word).name for word in shlex.split(command) if "{" not in word)
            print(f"{name:14} {' '.join(times)} {memory:5.0f} MB  {tool}", flush=True)


if __name__ == "__main__":
    main()
