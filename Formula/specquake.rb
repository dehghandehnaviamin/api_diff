# Written by packaging/homebrew.sh on every release. Do not edit.
class Specquake < Formula
  desc "Detect breaking changes between two OpenAPI (3.0 or 3.1) specifications"
  homepage "https://github.com/dehghandehnaviamin/specquake"
  version "0.5.0"
  license "MIT"

  on_macos do
    on_arm do
      url "https://github.com/dehghandehnaviamin/specquake/releases/download/v0.5.0/specquake-macos-arm64.tar.gz"
      sha256 "f1b30e115364c1406c4a62968af4433b3f30d2284d26e82d1c475195ee690fa0"
    end
    on_intel do
      url "https://github.com/dehghandehnaviamin/specquake/releases/download/v0.5.0/specquake-macos-x64.tar.gz"
      sha256 "4c7a43439b00a36bfcb1fe0ae7864709577cd503b5e0c3e95cad26ede80a8352"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/dehghandehnaviamin/specquake/releases/download/v0.5.0/specquake-linux-arm64.tar.gz"
      sha256 "b65f78e53bd359dd01e2e65a460a4788e49022345b803f14795a2cf17f81aae2"
    end
    on_intel do
      url "https://github.com/dehghandehnaviamin/specquake/releases/download/v0.5.0/specquake-linux-x64.tar.gz"
      sha256 "a2a0570c0acccf3898b8871721be4aeece3f5bc8abe00e079b21b8fcd744b4c5"
    end
  end

  def install
    bin.install "specquake"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/specquake --version")
  end
end
