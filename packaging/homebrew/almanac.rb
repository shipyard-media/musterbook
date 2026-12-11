# Draft Homebrew formula for Almanac. Not published.
# The name "Almanac" is still under a collision check; if it changes, rename the class, the
# archive names and the binary below together.
# sha256 values are placeholders: fill them from the .sha256 files of a published release.
class Almanac < Formula
  desc "Memory, skills and routines for AI agents as plain Markdown, with an MCP server"
  homepage "https://github.com/toddw/almanac"
  version "0.1.0"
  license "Apache-2.0"

  on_macos do
    on_arm do
      url "https://github.com/toddw/almanac/releases/download/v#{version}/almanac-v#{version}-aarch64-apple-darwin.tar.gz"
      sha256 "0000000000000000000000000000000000000000000000000000000000000000"
    end
    on_intel do
      url "https://github.com/toddw/almanac/releases/download/v#{version}/almanac-v#{version}-x86_64-apple-darwin.tar.gz"
      sha256 "0000000000000000000000000000000000000000000000000000000000000000"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/toddw/almanac/releases/download/v#{version}/almanac-v#{version}-aarch64-unknown-linux-gnu.tar.gz"
      sha256 "0000000000000000000000000000000000000000000000000000000000000000"
    end
    on_intel do
      url "https://github.com/toddw/almanac/releases/download/v#{version}/almanac-v#{version}-x86_64-unknown-linux-gnu.tar.gz"
      sha256 "0000000000000000000000000000000000000000000000000000000000000000"
    end
  end

  def install
    bin.install "almanac"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/almanac --version")
    ENV["ALMANAC_HOME"] = (testpath/"Almanac").to_s
    ENV["ALMANAC_CACHE"] = (testpath/"cache").to_s
    system bin/"almanac", "init"
    assert_predicate testpath/"Almanac/memory", :directory?
  end
end
