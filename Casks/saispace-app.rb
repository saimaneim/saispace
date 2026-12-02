cask "saispace-app" do
  version "0.2.0"

  on_arm do
    sha256 "91f70596097984670e70ba6be074934b115dff7de7de4878c8ae2e5fa8a36123"
    url "https://github.com/saimaneim/saispace/releases/download/v0.2.0/saispace-v0.2.0-macos-arm64.tar.gz"
  end
  on_intel do
    sha256 "c49b272c1283c9e57365f8a9820b84ab1fe237ccf0cb7a72c12cfc7c0c9bf9de"
    url "https://github.com/saimaneim/saispace/releases/download/v0.2.0/saispace-v0.2.0-macos-x64.tar.gz"
  end

  name "saispace"
  desc "Local-first memory, plan and project context shared by coding agents"
  homepage "https://github.com/saimaneim/saispace"

  app "saispace.app"

  caveats <<~EOS
    saispace.app is signed ad-hoc, not notarized. On first launch macOS may
    refuse it: right-click the app and choose Open, or run
    xattr -dr com.apple.quarantine "#{appdir}/saispace.app"
    Notarization requires the paid Apple Developer Program.
  EOS
end
