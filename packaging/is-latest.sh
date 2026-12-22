#!/usr/bin/env bash
# Succeeds if a tag is the highest released version, so that finishing an older release late, or
# running it again, does not replace what a newer one published: is-latest.sh TAG
set -euo pipefail

# Pre-releases have a hyphen, and are never the latest.
latest="$(git ls-remote --tags --refs --sort=-version:refname origin 'v*' \
  | awk '!/-/ && !found++ { sub(".*/", ""); print }')"
if [ "$latest" != "$1" ]; then
  echo "$1 is not the latest version (${latest:-none})"
  exit 1
fi
