class Saispace < Formula
  desc "Local-first memory, plan and project context shared by coding agents"
  homepage "https://github.com/saimaneim/saispace"
  version "0.2.1"
  license "MIT"

  on_macos do
    on_arm do
      url "https://github.com/saimaneim/saispace/releases/download/v0.2.1/saispace-v0.2.1-macos-arm64.tar.gz"
      sha256 "51bb6dff766df356c74e721fe5e02202f4ab2fc47f2b013967b763e291c31c20"
    end
    on_intel do
      url "https://github.com/saimaneim/saispace/releases/download/v0.2.1/saispace-v0.2.1-macos-x64.tar.gz"
      sha256 "17a47c1efb54fb368d05b4716c99ad8691b43f297e5ad16e3a6f445708a548a3"
    end
  end

  on_linux do
    on_intel do
      url "https://github.com/saimaneim/saispace/releases/download/v0.2.1/saispace-v0.2.1-linux-x64.tar.gz"
      sha256 "46950f15a62569056a433fd8aaf196ae45cffc5b72ef954aae2effe51faf49ec"
    end
  end

  def install
    bin.install "sai", "saispace-mcp"
  end

  test do
    system bin/"sai", "--version"
  end
end
