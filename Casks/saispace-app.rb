cask "saispace-app" do
  version "0.2.1"

  on_arm do
    sha256 "51bb6dff766df356c74e721fe5e02202f4ab2fc47f2b013967b763e291c31c20"
    url "https://github.com/saimaneim/saispace/releases/download/v0.2.1/saispace-v0.2.1-macos-arm64.tar.gz"
  end
  on_intel do
    sha256 "17a47c1efb54fb368d05b4716c99ad8691b43f297e5ad16e3a6f445708a548a3"
    url "https://github.com/saimaneim/saispace/releases/download/v0.2.1/saispace-v0.2.1-macos-x64.tar.gz"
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
