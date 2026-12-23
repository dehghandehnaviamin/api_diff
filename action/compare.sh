#!/usr/bin/env bash
# Compares the specifications, reports the result, and fails if the changes are severe enough.
set -euo pipefail

out="$(mktemp -d)"

# Reports $out/report.md. Without changes, only an earlier comment is worth updating.
comment() {
  local total="$1" login mine marker comments existing
  # Tokens of apps, such as the one of the job, cannot ask who they are.
  if login="$(gh api user --jq .login 2> /dev/null)"; then
    mine=".user.login == \"$login\""
  else
    mine='.user.type == "Bot"'
  fi
  # One comment per specification, recognized by a marker that readers do not see.
  marker="<!-- specquake $(printf %s "$SPEC" | git hash-object --stdin) -->"
  comments="repos/$GITHUB_REPOSITORY/issues/$PULL_REQUEST/comments"
  existing="$(gh api --paginate "$comments" \
    --jq ".[] | select($mine and (.body | startswith(\"$marker\"))) | .id")" || return
  existing="${existing%%$'\n'*}"
  if [ "$total" -eq 0 ] && [ -z "$existing" ]; then return; fi

  # GitHub rejects comments over 65536 characters. Counting bytes stays on the safe side.
  {
    echo "$marker"
    LC_ALL=C awk '{ size += length($0) + 1 } size > 60000 { cut = 1; exit } { print }
      END { if (cut) print "\n_The report is too long for a comment. The rest is in the job summary._" }' \
      "$out/report.md"
  } > "$out/comment.md"
  if [ -n "$existing" ]; then
    gh api --silent -X PATCH "repos/$GITHUB_REPOSITORY/issues/comments/$existing" -F body=@"$out/comment.md"
  else
    gh api --silent "$comments" -F body=@"$out/comment.md"
  fi
}

comment_if_wanted() {
  if [ "$COMMENT" != true ] || [ -z "$PULL_REQUEST" ]; then return; fi
  # Pull requests from forks get a read-only token. The job summary still has the report.
  comment "$1" || echo "::warning::Could not comment on the pull request. The job needs the 'pull-requests: write' permission."
}

if [ -z "$OLD" ]; then
  if [ -z "${GITHUB_BASE_REF:-}" ]; then
    echo "::error::Outside of pull requests, set 'old' to what the specification is compared with."
    exit 2
  fi
  # The checkout is usually shallow and does not have the target branch.
  git fetch --quiet --no-tags --depth=1 origin "refs/heads/$GITHUB_BASE_REF"
  base="$(git rev-parse FETCH_HEAD)"
  if ! git cat-file -e "$base:$SPEC" 2> /dev/null; then
    echo "::notice::$SPEC does not exist on $GITHUB_BASE_REF, so there is nothing to compare."
    echo "The specification does not exist on the target branch, so there is nothing to compare." > "$out/report.md"
    comment_if_wanted 0
    exit 0
  fi
  OLD="$base:$SPEC"
fi

args=("$OLD" "$SPEC" --quiet --json "$out/report.json" --markdown "$out/report.md")
if [ "$FAIL_ON" != none ]; then args+=(--fail-on "$FAIL_ON"); fi
if [ -n "$CONFIG" ]; then args+=(--config "$CONFIG"); fi
if [ -n "$SARIF" ]; then args+=(--sarif "$SARIF"); fi

status=0
specquake "${args[@]}" || status=$?
if [ "$status" -gt 1 ]; then
  echo "::error::specquake could not compare the specifications."
  exit "$status"
fi

cat "$out/report.md" >> "$GITHUB_STEP_SUMMARY"
jq -r '"score=\(.compatibility.score)",
  "version-bump=\(.version_recommendation.bump)",
  "breaking=\(.compatibility.breaking_count)"' "$out/report.json" | tr -d '\r' >> "$GITHUB_OUTPUT"
total="$(jq '.statistics.total_changes' "$out/report.json" | tr -d '\r')"
comment_if_wanted "$total"

if [ "$status" -ne 0 ]; then
  echo "::error file=$SPEC::Changes of severity '$FAIL_ON' or worse were found. See the job summary."
fi
exit "$status"
