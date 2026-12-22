#!/usr/bin/env bash
# Prints the Homebrew formula for a release: homebrew.sh VERSION SHA256SUMS
set -euo pipefail

version="$1"
sums="$2"
url="https://github.com/dehghandehnaviamin/api_diff/releases/download/v$version"

# The url and sha256 lines for one release asset.
asset() {
  local sha
  sha="$(awk -v name="$1" '$2 == name { print $1 }' "$sums")"
  test -n "$sha" || { echo "no checksum for $1" >&2; exit 1; }
  printf '      url "%s/%s"\n      sha256 "%s"' "$url" "$1" "$sha"
}

macos_arm="$(asset api_diff-macos-arm64.tar.gz)"
macos_intel="$(asset api_diff-macos-x64.tar.gz)"
linux_arm="$(asset api_diff-linux-arm64.tar.gz)"
linux_intel="$(asset api_diff-linux-x64.tar.gz)"

cat <<RUBY
# Written by packaging/homebrew.sh on every release. Do not edit.
class ApiDiff < Formula
  desc "Detect breaking changes between two OpenAPI (3.0 or 3.1) specifications"
  homepage "https://github.com/dehghandehnaviamin/api_diff"
  version "$version"
  license "MIT"

  on_macos do
    on_arm do
$macos_arm
    end
    on_intel do
$macos_intel
    end
  end

  on_linux do
    on_arm do
$linux_arm
    end
    on_intel do
$linux_intel
    end
  end

  def install
    bin.install "api_diff"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/api_diff --version")
  end
end
RUBY
