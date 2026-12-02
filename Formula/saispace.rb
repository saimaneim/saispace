class Saispace < Formula
  desc "Local-first memory, plan and project context shared by coding agents"
  homepage "https://github.com/saimaneim/saispace"
  version "0.2.0"
  license "MIT"

  on_macos do
    on_arm do
      url "https://github.com/saimaneim/saispace/releases/download/v0.2.0/saispace-v0.2.0-macos-arm64.tar.gz"
      sha256 "91f70596097984670e70ba6be074934b115dff7de7de4878c8ae2e5fa8a36123"
    end
    on_intel do
      url "https://github.com/saimaneim/saispace/releases/download/v0.2.0/saispace-v0.2.0-macos-x64.tar.gz"
      sha256 "c49b272c1283c9e57365f8a9820b84ab1fe237ccf0cb7a72c12cfc7c0c9bf9de"
    end
  end

  on_linux do
    on_intel do
      url "https://github.com/saimaneim/saispace/releases/download/v0.2.0/saispace-v0.2.0-linux-x64.tar.gz"
      sha256 "cbe802c647f1e2c4fa77e18243400006497c06da60cded26cdde6ee8d9efc276"
    end
  end

  def install
    bin.install "sai", "saispace-mcp"
  end

  test do
    system bin/"sai", "--version"
  end
end
