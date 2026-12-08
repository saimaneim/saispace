cask "saispace-app" do
  version "0.2.3"

  on_arm do
    sha256 "51d9c644e90a8bcb31161dcab5640ed79e2ae7e9f4475cee4aad52497039bffb"
    url "https://github.com/saimaneim/saispace/releases/download/v0.2.3/saispace-v0.2.3-macos-arm64.tar.gz"
  end
  on_intel do
    sha256 "82a68d4845555607d08abb94812e65d3337cec8de5a3ea7ce095fd20aa77f0dc"
    url "https://github.com/saimaneim/saispace/releases/download/v0.2.3/saispace-v0.2.3-macos-x64.tar.gz"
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
