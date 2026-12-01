class Saispace < Formula
  desc "Local-first memory, plan and project context shared by coding agents"
  homepage "https://github.com/saimaneim/saispace"
  version "0.1.11"
  license "MIT"

  on_macos do
    on_arm do
      url "https://github.com/saimaneim/saispace/releases/download/v0.1.11/saispace-v0.1.11-macos-arm64.tar.gz"
      sha256 "f9e1b2d7d84d8fc7601d2e58dce02134931d29b1d85591db7aeff1d244105d4a"
    end
    on_intel do
      url "https://github.com/saimaneim/saispace/releases/download/v0.1.11/saispace-v0.1.11-macos-x64.tar.gz"
      sha256 "f2f6352134c571d3a670d418d83a045c8411af01663a8d1450024f3f03edaff4"
    end
  end

  on_linux do
    on_intel do
      url "https://github.com/saimaneim/saispace/releases/download/v0.1.11/saispace-v0.1.11-linux-x64.tar.gz"
      sha256 "fcf18898d06aee444d078a23fe645a560099c7659a3211ac15468305f2bdb816"
    end
  end

  def install
    bin.install "sai", "saispace-mcp"
  end

  test do
    system bin/"sai", "--version"
  end
end
