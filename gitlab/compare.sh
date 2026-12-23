#!/bin/sh
# Compares the specification of a merge request with the one on the target branch, keeps a comment
# on the merge request up to date, and fails if the changes are severe enough. The container image
# has this script as `specquake_gitlab`. It writes specquake.html, specquake.md and
# specquake-code-quality.json.
#
# SPECQUAKE_SPEC     path of the specification, from the root of the repository
# SPECQUAKE_OLD      what to compare with: a file, or REVISION:PATH (default: the target branch)
# SPECQUAKE_FAIL_ON  breaking (default), likely-breaking, warning, or none
# SPECQUAKE_CONFIG   path of the configuration file (default: specquake.toml, if there is one)
# SPECQUAKE_TOKEN    access token with the `api` scope for the comment. Without one, no comment
set -eu

spec="${SPECQUAKE_SPEC:?Set SPECQUAKE_SPEC to the path of the specification}"
spec="${spec#./}"
old="${SPECQUAKE_OLD:-}"
fail_on="${SPECQUAKE_FAIL_ON:-breaking}"
merge_request="${CI_MERGE_REQUEST_IID:-}"

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

# Calls the API of the GitLab server that runs the job: METHOD PATH [FILE WITH JSON].
api() {
  method="$1" url="$CI_API_V4_URL/$2" data="${3:-}"
  set -- --silent --show-error --fail --max-time 30 --request "$method" --header "@$tmp/headers"
  if [ -n "$data" ]; then set -- "$@" --header "Content-Type: application/json" --data "@$data"; fi
  if [ -s "$tmp/ca.crt" ]; then set -- "$@" --cacert "$tmp/ca.crt"; fi
  curl "$@" "$url"
}

# Prints the ID of the earlier comment about this specification, if there is one.
find_comment() {
  page=1
  while :; do
    api GET "$notes?sort=asc&order_by=created_at&per_page=100&page=$page" > "$tmp/notes.json" || return
    id="$(jq -r --argjson me "$me" --arg marker "$marker" \
      '[.[] | select(.author.id == $me and (.body | startswith($marker))) | .id][0] // empty' \
      "$tmp/notes.json")" || return
    if [ -n "$id" ]; then echo "$id"; return; fi
    count="$(jq length "$tmp/notes.json")" || return
    if [ "$count" -lt 100 ]; then return; fi
    page=$((page + 1))
  done
}

# Reports specquake.md. Without changes, only an earlier comment is worth updating.
comment() {
  # Not an argument of curl, because other processes can see those.
  printf 'PRIVATE-TOKEN: %s\n' "$SPECQUAKE_TOKEN" > "$tmp/headers"
  # Servers with a certificate of their own. The runner may only know part of the chain of others.
  if [ -s "${CI_SERVER_TLS_CA_FILE:-}" ]; then
    cat "$CI_SERVER_TLS_CA_FILE" > "$tmp/ca.crt"
    if [ -r /etc/ssl/certs/ca-certificates.crt ]; then
      echo | cat - /etc/ssl/certs/ca-certificates.crt >> "$tmp/ca.crt"
    fi
  fi

  notes="projects/$CI_MERGE_REQUEST_PROJECT_ID/merge_requests/$merge_request/notes"
  # One comment per specification, recognized by a marker that readers do not see.
  marker="<!-- specquake $(printf %s "$spec" | git hash-object --stdin) -->"
  api GET user > "$tmp/user.json" || return
  me="$(jq .id "$tmp/user.json")" || return
  existing="$(find_comment)" || return
  if [ "$1" -eq 0 ] && [ -z "$existing" ]; then return; fi

  {
    echo "$marker"
    # GitLab accepts more, but nobody reads it in a comment.
    LC_ALL=C awk '{ size += length($0) + 1 } size > 60000 { cut = 1; exit } { print }
      END { if (cut) print "\n_The report is too long for a comment._" }' specquake.md
    if [ -n "${CI_JOB_URL:-}" ]; then
      printf '\n[Full report](%s/artifacts/browse)\n' "$CI_JOB_URL"
    fi
  } > "$tmp/comment.md"
  jq -Rs '{body: .}' "$tmp/comment.md" > "$tmp/comment.json" || return
  if [ -n "$existing" ]; then
    api PUT "$notes/$existing" "$tmp/comment.json" > /dev/null
  else
    api POST "$notes" "$tmp/comment.json" > /dev/null
  fi
}

comment_if_wanted() {
  if [ -z "$merge_request" ]; then return; fi
  if [ -z "${SPECQUAKE_TOKEN:-}" ]; then
    echo "No comment on the merge request, because SPECQUAKE_TOKEN is not set."
    return
  fi
  comment "$1" ||
    echo "WARNING: Could not comment on the merge request. SPECQUAKE_TOKEN needs the 'api' scope and the Reporter role." >&2
}

if [ -z "$old" ]; then
  # GitLab only shows the findings of a merge request if the target branch has a report as well.
  echo "[]" > specquake-code-quality.json
  if [ -z "$merge_request" ]; then
    echo "Not a merge request, so there is nothing to compare."
    exit 0
  fi
  # With merged results, the job runs on a merge with the target branch as it is now. Otherwise, it
  # runs on the source branch, which may be behind.
  base="${CI_MERGE_REQUEST_PIPELINE_BASE_SHA:-${CI_MERGE_REQUEST_TARGET_BRANCH_SHA:-$CI_MERGE_REQUEST_DIFF_BASE_SHA}}"
  if ! git cat-file -e "$base^{commit}" 2> /dev/null &&
    ! git fetch --quiet --no-tags --depth=1 origin "$base"; then
    echo "ERROR: Commit $base of the target branch is missing. Set the variable GIT_DEPTH to \"0\"." >&2
    exit 2
  fi
  if ! git cat-file -e "$base:$spec" 2> /dev/null; then
    echo "$spec does not exist on the target branch, so there is nothing to compare." | tee specquake.md
    comment_if_wanted 0
    exit 0
  fi
  old="$base:$spec"
fi

set -- "$old" "$spec" --quiet --json "$tmp/report.json" --html specquake.html \
  --markdown specquake.md --code-quality specquake-code-quality.json
if [ -n "${SPECQUAKE_CONFIG:-}" ]; then set -- "$@" --config "$SPECQUAKE_CONFIG"; fi
# What is already on a branch was accepted when it was merged.
if [ "$fail_on" != none ] && [ -n "$merge_request" ]; then set -- "$@" --fail-on "$fail_on"; fi

status=0
specquake "$@" || status=$?
if [ "$status" -gt 1 ]; then
  echo "ERROR: specquake could not compare the specifications." >&2
  exit "$status"
fi

jq -r '"Compatibility: \(.compatibility.score)/100, version: \(.version_recommendation.bump), changes: \(.statistics.total_changes)",
  (("BREAKING", "LIKELY_BREAKING", "WARNING") as $severity
    | .changes[] | select(.severity == $severity) | "  [\($severity | split("_") | join(" "))] \(.path): \(.title)")' \
  "$tmp/report.json"
comment_if_wanted "$(jq .statistics.total_changes "$tmp/report.json")"

if [ "$status" -ne 0 ]; then
  echo "ERROR: Changes of severity '$fail_on' or worse were found. See the artifacts for the report." >&2
fi
exit "$status"
