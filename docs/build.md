# Build and release

## Requirements

- Rust stable (edition 2024)
- [Bun](https://bun.sh) 1.4.5+ for `apps/desktop` and `integrations/opencode`
- Tauri 2 system dependencies to build the desktop app

## Build from source

```sh
cargo build --release -p saispace-cli -p saispace-mcp

cargo install --path crates/cli   # installs `sai`
cargo install --path crates/mcp   # installs `saispace-mcp`
```

Desktop app:

```sh
cd apps/desktop
bun install
bunx tauri dev      # or: bunx tauri build
```

## Tests

```sh
cargo test --workspace

cd apps/desktop
bun run check   # typecheck (bun check --no-script)
bun run lint    # bun lint + bun fmt --check
bun test        # frontend end-to-end tests
```

## Releases

Releases are cut by [release-please](https://github.com/googleapis/release-please):
merges to `main` feed an open release PR whose version and changelog come from
the Conventional Commits. Merging that PR tags `vX.Y.Z` and publishes `sai`,
`saispace-mcp` and the desktop app (`saispace`) for linux-x64, macos-arm64,
macos-x64 and windows-x64, plus `SHA256SUMS`, `install.sh` and the Homebrew
formula (also committed to `Formula/`).

`sai upgrade` (alias `update`) installs the latest release next to the running
`sai`; `sai upgrade --check` only reports the version; `sai --version` prints
the version and commit.

## Release assets

A `v*.*.*` tag builds `saispace-<tag>-linux-x64.tar.gz`,
`macos-arm64`, `macos-x64` and `windows-x64.zip`, plus `install.sh`,
`saispace.rb` and `SHA256SUMS`; `release-please` calls `release.yml` through
`workflow_call`. v0.1.12 published all of them, so the pipeline is healthy.
`.agents/links/release-docs-drift.toml` asks for this section when the workflow
changes.
