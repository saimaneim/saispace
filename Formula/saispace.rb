class Saispace < Formula
  desc "Local-first memory, plan and project context shared by coding agents"
  homepage "https://github.com/saimaneim/saispace"
  version "0.2.2"
  license "MIT"

  on_macos do
    on_arm do
      url "https://github.com/saimaneim/saispace/releases/download/v0.2.2/saispace-v0.2.2-macos-arm64.tar.gz"
      sha256 "e9af3032243b76bd3bc249fc6718909edadd1087cec4fd6365f296db274f47ec"
    end
    on_intel do
      url "https://github.com/saimaneim/saispace/releases/download/v0.2.2/saispace-v0.2.2-macos-x64.tar.gz"
      sha256 "8d42b91cfd9ce48815feb646daccd1510533d966c320b7a6d449471d80d0c5fe"
    end
  end

  on_linux do
    on_intel do
      url "https://github.com/saimaneim/saispace/releases/download/v0.2.2/saispace-v0.2.2-linux-x64.tar.gz"
      sha256 "cb835e0e508ec2b4f7f47a1270481e96f784330a8134efc07548d054ca3fd3c4"
    end
  end

  def install
    bin.install "sai", "saispace-mcp"
  end

  test do
    system bin/"sai", "--version"
  end
end
