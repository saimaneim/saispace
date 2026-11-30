class Saispace < Formula
  desc "Local-first memory, plan and project context shared by coding agents"
  homepage "https://github.com/saimaneim/saispace"
  version "0.1.10"
  license "MIT"

  on_macos do
    on_arm do
      url "https://github.com/saimaneim/saispace/releases/download/v0.1.10/saispace-v0.1.10-macos-arm64.tar.gz"
      sha256 "404dc39ea2d95251b96df55d6f3b733482292a6e2bfdcaec8c35e9e71b004759"
    end
    on_intel do
      url "https://github.com/saimaneim/saispace/releases/download/v0.1.10/saispace-v0.1.10-macos-x64.tar.gz"
      sha256 "28489033300993b39f4afccfbe5896aaf67086c6ec818b9efb7613fe720e70ec"
    end
  end

  on_linux do
    on_intel do
      url "https://github.com/saimaneim/saispace/releases/download/v0.1.10/saispace-v0.1.10-linux-x64.tar.gz"
      sha256 "172246f91558af142e040a31e447967ce2f511c0daf8d695d5d69e9436f95b24"
    end
  end

  def install
    bin.install "sai", "saispace-mcp"
  end

  test do
    system bin/"sai", "--version"
  end
end
