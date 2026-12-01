class Saispace < Formula
  desc "Local-first memory, plan and project context shared by coding agents"
  homepage "https://github.com/saimaneim/saispace"
  version "0.1.11"
  license "MIT"

  on_macos do
    on_arm do
      url "https://github.com/saimaneim/saispace/releases/download/v0.1.11/saispace-v0.1.11-macos-arm64.tar.gz"
      sha256 "748628de8342bab43f71b634b293f9619e89fc4f1f1acd1dc7d68fd8bc16612d"
    end
    on_intel do
      url "https://github.com/saimaneim/saispace/releases/download/v0.1.11/saispace-v0.1.11-macos-x64.tar.gz"
      sha256 "d13ff907f4872458ffaece7b782199edabd8d2d10d160b53addf0d9edce82693"
    end
  end

  on_linux do
    on_intel do
      url "https://github.com/saimaneim/saispace/releases/download/v0.1.11/saispace-v0.1.11-linux-x64.tar.gz"
      sha256 "89b0ec9a073951c0f2397dc6025b041d093474b0f90a0b6f39c32aedb8fbd3e7"
    end
  end

  def install
    bin.install "sai", "saispace-mcp"
  end

  test do
    system bin/"sai", "--version"
  end
end
