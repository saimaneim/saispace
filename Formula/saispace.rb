class Saispace < Formula
  desc "Local-first memory, plan and project context shared by coding agents"
  homepage "https://github.com/saimaneim/saispace"
  version "0.2.3"
  license "MIT"

  on_macos do
    on_arm do
      url "https://github.com/saimaneim/saispace/releases/download/v0.2.3/saispace-v0.2.3-macos-arm64.tar.gz"
      sha256 "51d9c644e90a8bcb31161dcab5640ed79e2ae7e9f4475cee4aad52497039bffb"
    end
    on_intel do
      url "https://github.com/saimaneim/saispace/releases/download/v0.2.3/saispace-v0.2.3-macos-x64.tar.gz"
      sha256 "82a68d4845555607d08abb94812e65d3337cec8de5a3ea7ce095fd20aa77f0dc"
    end
  end

  on_linux do
    on_intel do
      url "https://github.com/saimaneim/saispace/releases/download/v0.2.3/saispace-v0.2.3-linux-x64.tar.gz"
      sha256 "96b1a4ff0195161293edff4aea67cfe380d967ade3f268da21c84829e817177a"
    end
  end

  def install
    bin.install "sai", "saispace-mcp"
  end

  test do
    system bin/"sai", "--version"
  end
end
