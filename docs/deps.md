# Dependency matrix

## Tree-sitter

The runtime is `tree-sitter 0.27.2`. Every grammar uses
`tree-sitter-language 0.1`, the Rust binding crate; that is not the generated
grammar ABI the runtime validates. Tree-sitter `0.27.2` accepts generated ABI
versions 13 to 15, so a grammar update must stay inside that range; check the
generated `parser.c` when a grammar crate moves.

| Crate | Version | Languages |
| --- | --- | --- |
| `tree-sitter` | `=0.27.2` | runtime |
| `tree-sitter-rust` | `=0.24.2` | Rust |
| `tree-sitter-python` | `=0.25.0` | Python |
| `tree-sitter-typescript` | `=0.23.2` | TypeScript, TSX |
| `tree-sitter-javascript` | `=0.25.0` | JavaScript, JSX |
| `tree-sitter-go` | `=0.25.0` | Go |

Exact pins make `anchor::PARSER_VERSION` deterministic. A dependency pin alone
does not invalidate `symbol_parse_meta`: bump the `PARSER_VERSION` literal in
`crates/core/src/anchor/parser.rs` whenever a grammar update, a token
normalization change or a change to how symbols are extracted (names, kinds,
ranges) affects parser output.

Hash-only changes are rebaselined by a refresh. A change to a symbol's
qualified name or kind is an identity change instead: it creates a new row and
tombstones the old one, so refresh cannot move the existing anchor even when
the file is unchanged. Those updates need an anchor migration or manual
re-anchoring. A parser update can also let a different declaration take over
the same `(qualified_name, kind)` key; the index overwrites that row in place
and refresh cannot tell the declarations apart. When the file blob and parser
version still match, refresh can rebaseline the existing anchor to the new
declaration and report it `fresh`. Re-anchor those memories after such a
change.

Refresh only rebaselines after the index uses the current `PARSER_VERSION` and
the indexed and on-disk blobs both match the anchor's saved blob. Reindex an
unchanged file before the refresh. A source edit blocks automatic rebaselining
because the blob moved, but status can still be `fresh` when the symbol hash
did not change; the two outcomes are independent. An anchor saved before blobs
were recorded cannot be rebaselined after a parser bump. Refresh still judges
it against its saved hash, and a matching hash stays fresh. Anchor the memory
again with the existing `--kind` to record a blob and keep the policy.

## Other

- `ignore = 0.4.35` walks source files and respects `.gitignore`.
- `proptest = 1.12` is a dev-dependency for the normalization properties.
- `blake3` is the existing workspace hash crate.
