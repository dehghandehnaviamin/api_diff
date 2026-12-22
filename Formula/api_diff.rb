# Written by packaging/homebrew.sh on every release. Do not edit.
class ApiDiff < Formula
  desc "Detect breaking changes between two OpenAPI (3.0 or 3.1) specifications"
  homepage "https://github.com/dehghandehnaviamin/api_diff"
  version "0.2.1"
  license "MIT"

  on_macos do
    on_arm do
      url "https://github.com/dehghandehnaviamin/api_diff/releases/download/v0.2.1/api_diff-macos-arm64.tar.gz"
      sha256 "021c7c22de7328d1b83c4e1ccbe9399911f6ea0cba837e8d91385d63372dec55"
    end
    on_intel do
      url "https://github.com/dehghandehnaviamin/api_diff/releases/download/v0.2.1/api_diff-macos-x64.tar.gz"
      sha256 "919ade6fddf245367e2c3e47d013625b7fcd4432981109b3d287c179ebcf5346"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/dehghandehnaviamin/api_diff/releases/download/v0.2.1/api_diff-linux-arm64.tar.gz"
      sha256 "5c7e48becdf70aa6ee1223813b3ed9aa84b27c34e86b6fb3e7f5d982230a0fc1"
    end
    on_intel do
      url "https://github.com/dehghandehnaviamin/api_diff/releases/download/v0.2.1/api_diff-linux-x64.tar.gz"
      sha256 "dfb96193fc2627657132a855a2439f2b1c6471ef444a8c5026a6e90b4da3080a"
    end
  end

  def install
    bin.install "api_diff"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/api_diff --version")
  end
end
