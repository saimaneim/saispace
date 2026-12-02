#!/usr/bin/env bash
# Prints a Homebrew cask for the macOS release archives in <dist>:
#   scripts/homebrew-cask.sh v0.1.12 dist > Casks/saispace-app.rb
# The token is `saispace-app` so it does not collide with the `saispace`
# formula, which keeps installing the CLI and MCP binaries.
set -euo pipefail

tag="$1"
dist="$2"
version="${tag#v}"
base="https://github.com/saimaneim/saispace/releases/download/$tag"

sha256_of() {
  local name="saispace-$tag-$1.tar.gz"
  local file="$dist/$name"
  if [ ! -f "$file" ]; then
    echo "missing $file" >&2
    exit 1
  fi
  # A cask that installs an app the archive does not ship can only fail on the
  # user's machine: reject it here instead.
  if ! tar -tzf "$file" | grep -qx 'saispace.app/'; then
    echo "$file does not contain saispace.app" >&2
    exit 1
  fi
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$file" | cut -d' ' -f1
  else
    shasum -a 256 "$file" | cut -d' ' -f1
  fi
}

arm_sha=$(sha256_of macos-arm64)
intel_sha=$(sha256_of macos-x64)

cat <<RUBY
cask "saispace-app" do
  version "$version"

  on_arm do
    sha256 "$arm_sha"
    url "$base/saispace-$tag-macos-arm64.tar.gz"
  end
  on_intel do
    sha256 "$intel_sha"
    url "$base/saispace-$tag-macos-x64.tar.gz"
  end

  name "saispace"
  desc "Local-first memory, plan and project context shared by coding agents"
  homepage "https://github.com/saimaneim/saispace"
  license "MIT"

  app "saispace.app"

  caveats <<~EOS
    saispace.app is signed ad-hoc, not notarized. On first launch macOS may
    refuse it: right-click the app and choose Open, or run
    xattr -dr com.apple.quarantine "#{appdir}/saispace.app"
    Notarization requires the paid Apple Developer Program.
  EOS
end
RUBY
