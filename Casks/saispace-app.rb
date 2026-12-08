cask "saispace-app" do
  version "0.2.2"

  on_arm do
    sha256 "e9af3032243b76bd3bc249fc6718909edadd1087cec4fd6365f296db274f47ec"
    url "https://github.com/saimaneim/saispace/releases/download/v0.2.2/saispace-v0.2.2-macos-arm64.tar.gz"
  end
  on_intel do
    sha256 "8d42b91cfd9ce48815feb646daccd1510533d966c320b7a6d449471d80d0c5fe"
    url "https://github.com/saimaneim/saispace/releases/download/v0.2.2/saispace-v0.2.2-macos-x64.tar.gz"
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
