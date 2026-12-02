# Dependency matrix

## Tree-sitter

The runtime is `tree-sitter 0.27.2`. Every grammar uses
`tree-sitter-language 0.1`, which is the ABI the runtime expects, so the
grammar versions do not need to match the runtime version.

| Crate | Version | Languages |
| --- | --- | --- |
| `tree-sitter` | `=0.27.2` | runtime |
| `tree-sitter-rust` | `=0.24.2` | Rust |
| `tree-sitter-python` | `=0.25.0` | Python |
| `tree-sitter-typescript` | `=0.23.2` | TypeScript, TSX |
| `tree-sitter-javascript` | `=0.25.0` | JavaScript, JSX |
| `tree-sitter-go` | `=0.25.0` | Go |

Exact pins make `anchor::PARSER_VERSION` deterministic: a parser update
invalidates `symbol_parse_meta` instead of silently changing hashes.

## Other

- `ignore = 0.4.35` walks source files and respects `.gitignore`.
- `proptest = 1.12` is a dev-dependency for the normalization properties.
- `blake3` is the existing workspace hash crate.
