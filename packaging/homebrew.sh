#!/usr/bin/env bash
# Prints the Homebrew formula for a release: homebrew.sh VERSION SHA256SUMS
set -euo pipefail

version="$1"
sums="$2"
url="https://github.com/dehghandehnaviamin/specquake/releases/download/v$version"

# The url and sha256 lines for one release asset.
asset() {
  local sha
  sha="$(awk -v name="$1" '$2 == name { print $1 }' "$sums")"
  test -n "$sha" || { echo "no checksum for $1" >&2; exit 1; }
  printf '      url "%s/%s"\n      sha256 "%s"' "$url" "$1" "$sha"
}

macos_arm="$(asset specquake-macos-arm64.tar.gz)"
macos_intel="$(asset specquake-macos-x64.tar.gz)"
linux_arm="$(asset specquake-linux-arm64.tar.gz)"
linux_intel="$(asset specquake-linux-x64.tar.gz)"

cat <<RUBY
# Written by packaging/homebrew.sh on every release. Do not edit.
class Specquake < Formula
  desc "Detect breaking changes between two OpenAPI (3.0 or 3.1) specifications"
  homepage "https://github.com/dehghandehnaviamin/specquake"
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
    bin.install "specquake"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/specquake --version")
  end
end
RUBY
