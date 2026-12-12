# Draft Homebrew formula for Musterbook. Not published.
# sha256 values are placeholders: fill them from the .sha256 files of a published release.
class Musterbook < Formula
  desc "Memory, skills and routines for AI agents as plain Markdown, with an MCP server"
  homepage "https://github.com/shipyard-media/musterbook"
  version "0.1.0"
  license "Apache-2.0"

  on_macos do
    on_arm do
      url "https://github.com/shipyard-media/musterbook/releases/download/v#{version}/musterbook-v#{version}-aarch64-apple-darwin.tar.gz"
      sha256 "0000000000000000000000000000000000000000000000000000000000000000"
    end
    on_intel do
      url "https://github.com/shipyard-media/musterbook/releases/download/v#{version}/musterbook-v#{version}-x86_64-apple-darwin.tar.gz"
      sha256 "0000000000000000000000000000000000000000000000000000000000000000"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/shipyard-media/musterbook/releases/download/v#{version}/musterbook-v#{version}-aarch64-unknown-linux-gnu.tar.gz"
      sha256 "0000000000000000000000000000000000000000000000000000000000000000"
    end
    on_intel do
      url "https://github.com/shipyard-media/musterbook/releases/download/v#{version}/musterbook-v#{version}-x86_64-unknown-linux-gnu.tar.gz"
      sha256 "0000000000000000000000000000000000000000000000000000000000000000"
    end
  end

  def install
    bin.install "musterbook"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/musterbook --version")
    ENV["MUSTERBOOK_HOME"] = (testpath/"Musterbook").to_s
    ENV["MUSTERBOOK_CACHE"] = (testpath/"cache").to_s
    system bin/"musterbook", "init"
    assert_predicate testpath/"Musterbook/memory", :directory?
  end
end
