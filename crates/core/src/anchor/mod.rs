//! Deterministic symbol anchoring: tokens, parsers and staleness verdicts.

pub mod index;
pub mod parser;
pub mod staleness;
pub mod tokens;

pub use index::index_repo;
pub use parser::{
    Lang, PARSER_VERSION, ParsedSymbol, ParserCache, decode_source, decode_source_with_offsets,
    parse_file, parse_file_checked,
};
pub use staleness::{
    AnchorKind, AnchorSnapshot, Policy, StaleReason, StalenessVerdict, SymbolSnapshot,
    evaluate_staleness, transitive_impact,
};
pub use tokens::{Token, body_hash, content_hash, normalize, signature_hash};
