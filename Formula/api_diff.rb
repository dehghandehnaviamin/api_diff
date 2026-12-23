# Written by packaging/homebrew.sh on every release. Do not edit.
class ApiDiff < Formula
  desc "Detect breaking changes between two OpenAPI (3.0 or 3.1) specifications"
  homepage "https://github.com/dehghandehnaviamin/api_diff"
  version "0.3.0"
  license "MIT"

  on_macos do
    on_arm do
      url "https://github.com/dehghandehnaviamin/api_diff/releases/download/v0.3.0/api_diff-macos-arm64.tar.gz"
      sha256 "05e05f03c0b792c79d9635c2960940f8c26237cf33ac13d6a14a2dc64b30b3fa"
    end
    on_intel do
      url "https://github.com/dehghandehnaviamin/api_diff/releases/download/v0.3.0/api_diff-macos-x64.tar.gz"
      sha256 "d3f67db5402f30b44000534bf1409c63773c93cb095832dd433848abeb7c013c"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/dehghandehnaviamin/api_diff/releases/download/v0.3.0/api_diff-linux-arm64.tar.gz"
      sha256 "ce963254841d8fd8ff3708f033d95293582e76b42087b6dee119d5b5a1aea270"
    end
    on_intel do
      url "https://github.com/dehghandehnaviamin/api_diff/releases/download/v0.3.0/api_diff-linux-x64.tar.gz"
      sha256 "07a225912b6f4354fdea93299de15b8a4ad5ded91561da8b6a8a40f71810cf9b"
    end
  end

  def install
    bin.install "api_diff"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/api_diff --version")
  end
end
