# Written by packaging/homebrew.sh on every release. Do not edit.
class ApiDiff < Formula
  desc "Detect breaking changes between two OpenAPI (3.0 or 3.1) specifications"
  homepage "https://github.com/dehghandehnaviamin/api_diff"
  version "0.2.0"
  license "MIT"

  on_macos do
    on_arm do
      url "https://github.com/dehghandehnaviamin/api_diff/releases/download/v0.2.0/api_diff-macos-arm64.tar.gz"
      sha256 "4b1e414cd7d5e240b9b7014d20e496ceb81e03b474ae5fff734434ba24279518"
    end
    on_intel do
      url "https://github.com/dehghandehnaviamin/api_diff/releases/download/v0.2.0/api_diff-macos-x64.tar.gz"
      sha256 "b8280f2cc57b46d09432820d3ef5409e1ae1c4378b8fec0f59c0c4300a3e2f54"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/dehghandehnaviamin/api_diff/releases/download/v0.2.0/api_diff-linux-arm64.tar.gz"
      sha256 "725deb37bb4ae089526351369c2f2b1ef80a578380f04830ceeab6afaff3f5cb"
    end
    on_intel do
      url "https://github.com/dehghandehnaviamin/api_diff/releases/download/v0.2.0/api_diff-linux-x64.tar.gz"
      sha256 "263500a4798d13e8f5b7d81f09e2c602a4133ca82e99545293c6f3b321cab0d3"
    end
  end

  def install
    bin.install "api_diff"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/api_diff --version")
  end
end
