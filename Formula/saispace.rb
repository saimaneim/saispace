class Saispace < Formula
  desc "Local-first memory, plan and project context shared by coding agents"
  homepage "https://github.com/saimaneim/saispace"
  version "0.1.9"
  license "MIT"

  on_macos do
    on_arm do
      url "https://github.com/saimaneim/saispace/releases/download/v0.1.9/saispace-v0.1.9-macos-arm64.tar.gz"
      sha256 "91ec0a62cbbeeb63ba0af2c691294a82b700599e1ba63547628678d052255810"
    end
    on_intel do
      url "https://github.com/saimaneim/saispace/releases/download/v0.1.9/saispace-v0.1.9-macos-x64.tar.gz"
      sha256 "c165a6716f3088014aa062abbcda86bece15eb0f29806920978fe7cc5b550f71"
    end
  end

  on_linux do
    on_intel do
      url "https://github.com/saimaneim/saispace/releases/download/v0.1.9/saispace-v0.1.9-linux-x64.tar.gz"
      sha256 "1cfb81b3d0b13c907f6fbf6ef78697edb1c079606a02e1521257034e27a0e762"
    end
  end

  def install
    bin.install "sai", "saispace-mcp"
  end

  test do
    system bin/"sai", "--version"
  end
end
