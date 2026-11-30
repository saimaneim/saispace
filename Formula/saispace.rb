class Saispace < Formula
  desc "Local-first memory, plan and project context shared by coding agents"
  homepage "https://github.com/saimaneim/saispace"
  version "0.1.8"
  license "MIT"

  on_macos do
    on_arm do
      url "https://github.com/saimaneim/saispace/releases/download/v0.1.8/saispace-v0.1.8-macos-arm64.tar.gz"
      sha256 "d493aee1aab8cb8b5f41300c6172173a1e53ae41515b700b644bbacc30f4114e"
    end
    on_intel do
      url "https://github.com/saimaneim/saispace/releases/download/v0.1.8/saispace-v0.1.8-macos-x64.tar.gz"
      sha256 "41c9c33e0e683644efaeb9d63caaa175d670ec2aaa02307145620cc9bf43be8a"
    end
  end

  on_linux do
    on_intel do
      url "https://github.com/saimaneim/saispace/releases/download/v0.1.8/saispace-v0.1.8-linux-x64.tar.gz"
      sha256 "c8da02da7f345d3d09fd7292e65050a849757a7f1ff92c9bda4348aedc34a06e"
    end
  end

  def install
    bin.install "sai", "saispace-mcp"
  end

  test do
    system bin/"sai", "--version"
  end
end
