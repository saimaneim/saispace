class Saispace < Formula
  desc "Local-first memory, plan and project context shared by coding agents"
  homepage "https://github.com/saimaneim/saispace"
  version "0.1.12"
  license "MIT"

  on_macos do
    on_arm do
      url "https://github.com/saimaneim/saispace/releases/download/v0.1.12/saispace-v0.1.12-macos-arm64.tar.gz"
      sha256 "d1bfefce167f1ff9ef2420741536db5e4c16114a118660cda555b943349683ed"
    end
    on_intel do
      url "https://github.com/saimaneim/saispace/releases/download/v0.1.12/saispace-v0.1.12-macos-x64.tar.gz"
      sha256 "4170e9a9307d973a771629359715a5ca2be80997a6e98d30b5c6ddd620965fce"
    end
  end

  on_linux do
    on_intel do
      url "https://github.com/saimaneim/saispace/releases/download/v0.1.12/saispace-v0.1.12-linux-x64.tar.gz"
      sha256 "c67885a0fe5e2e4dc4435a45e942a9dbd3a65a31bc272622fc542761e4320d76"
    end
  end

  def install
    bin.install "sai", "saispace-mcp"
  end

  test do
    system bin/"sai", "--version"
  end
end
