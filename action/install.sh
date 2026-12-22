#!/usr/bin/env bash
# Downloads a released binary, checks it against the published checksums and puts it on the PATH.
set -euo pipefail

releases="https://github.com/dehghandehnaviamin/api_diff/releases"

case "$RUNNER_OS-$RUNNER_ARCH" in
  Linux-X64) asset=api_diff-linux-x64.tar.gz ;;
  Linux-ARM64) asset=api_diff-linux-arm64.tar.gz ;;
  macOS-ARM64) asset=api_diff-macos-arm64.tar.gz ;;
  macOS-X64) asset=api_diff-macos-x64.tar.gz ;;
  Windows-X64) asset=api_diff-windows-x64.zip ;;
  *)
    echo "::error::There is no api_diff binary for $RUNNER_OS $RUNNER_ARCH. Install it yourself and set 'version: installed'."
    exit 1
    ;;
esac

if [ -z "$VERSION" ] && [[ "$ACTION_REF" =~ ^v[0-9]+\.[0-9]+\.[0-9]+ ]]; then
  VERSION="$ACTION_REF"
fi
if [ -n "$VERSION" ]; then
  url="$releases/download/v${VERSION#v}"
else
  url="$releases/latest/download"
fi

dir="$RUNNER_TEMP/api_diff"
mkdir -p "$dir"
cd "$dir"
for file in "$asset" SHA256SUMS; do
  curl -sSfL --retry 3 --connect-timeout 15 --max-time 120 -o "$file" "$url/$file"
done

# A missing entry leaves nothing to check, which must fail as well.
grep -F "  $asset" SHA256SUMS > expected
if command -v sha256sum > /dev/null; then
  sha256sum -c expected
else
  shasum -a 256 -c expected
fi

binary=api_diff
case "$asset" in
  *.zip)
    # Bash on the Windows runners has no unzip, but the tar that is part of Windows reads zip files.
    "$SYSTEMROOT/System32/tar.exe" -xf "$asset"
    binary=api_diff.exe
    ;;
  *) tar xzf "$asset" ;;
esac
"./$binary" --version
echo "$dir" >> "$GITHUB_PATH"
