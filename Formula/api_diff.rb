# Written by packaging/homebrew.sh on every release. Do not edit.
class ApiDiff < Formula
  desc "Detect breaking changes between two OpenAPI (3.0 or 3.1) specifications"
  homepage "https://github.com/dehghandehnaviamin/api_diff"
  version "0.4.0"
  license "MIT"

  on_macos do
    on_arm do
      url "https://github.com/dehghandehnaviamin/api_diff/releases/download/v0.4.0/api_diff-macos-arm64.tar.gz"
      sha256 "7853d6d981501f5236b731339183513e063e68e31fbb8d392a435e2884a8531d"
    end
    on_intel do
      url "https://github.com/dehghandehnaviamin/api_diff/releases/download/v0.4.0/api_diff-macos-x64.tar.gz"
      sha256 "4ad4faa9259df827bdebeefabb4b0c7965f951c2eb0517274f128aec30060500"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/dehghandehnaviamin/api_diff/releases/download/v0.4.0/api_diff-linux-arm64.tar.gz"
      sha256 "921c077c7ac983905ae243dc8eba19f34f9effbbc6fb4ab714f0ea4c83462bd4"
    end
    on_intel do
      url "https://github.com/dehghandehnaviamin/api_diff/releases/download/v0.4.0/api_diff-linux-x64.tar.gz"
      sha256 "76cd538f264e6e3f39517c2ba648137b3b45edc77ab6b7315ea2306b4dd956c2"
    end
  end

  def install
    bin.install "api_diff"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/api_diff --version")
  end
end
