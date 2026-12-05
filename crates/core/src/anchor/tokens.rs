//! Token normalization shared by every language.
//!
//! Whitespace is not a tree-sitter token, and comments are dropped here, so a
//! reformat or a comment change leaves the hashes untouched. Literals are kept
//! verbatim: changing `1` to `2` is a semantic change.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Token {
    pub kind: String,
    pub text: String,
}

impl Token {
    #[must_use]
    pub fn new(kind: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            kind: kind.into(),
            text: text.into(),
        }
    }

    fn ignorable(&self) -> bool {
        let kind = self.kind.as_str();
        // Comment and trivia kinds are named by every grammar. Operators such
        // as Python's `//` must stay: a `//` that becomes `//=` is a semantic
        // edit, not a comment.
        kind.contains("comment")
            || kind.contains("whitespace")
            || kind.starts_with("line_continuation")
    }
}

/// Drops comments and whitespace and keeps the token order.
#[must_use]
pub fn normalize(tokens: &[Token]) -> Vec<Token> {
    tokens
        .iter()
        .filter(|token| !token.ignorable())
        .cloned()
        .collect()
}

fn hash_tokens(tokens: &[Token]) -> String {
    let mut hasher = blake3::Hasher::new();
    for token in tokens.iter().filter(|token| !token.ignorable()) {
        // Length-prefixed fields keep token boundaries unambiguous even when
        // a token's text contains a NUL byte.
        hasher.update(&(token.kind.len() as u64).to_le_bytes());
        hasher.update(token.kind.as_bytes());
        hasher.update(&(token.text.len() as u64).to_le_bytes());
        hasher.update(token.text.as_bytes());
    }
    hasher.finalize().to_hex().to_string()
}

#[must_use]
pub fn body_hash(tokens: &[Token]) -> String {
    hash_tokens(tokens)
}

#[must_use]
pub fn signature_hash(tokens: &[Token]) -> String {
    hash_tokens(tokens)
}

/// `blake3(signature_hash_bytes || body_hash_bytes)` with the hex strings
/// encoded exactly as stored in the database.
#[must_use]
pub fn content_hash(signature_hash: &str, body_hash: &str) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(signature_hash.as_bytes());
    hasher.update(body_hash.as_bytes());
    hasher.finalize().to_hex().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(text: &str) -> Token {
        Token::new("identifier", text)
    }

    fn comment(text: &str) -> Token {
        Token::new("line_comment", text)
    }

    #[test]
    fn comments_and_whitespace_do_not_change_hashes() {
        let plain = vec![id("fn"), id("f"), id("("), id(")")];
        let with_comment = vec![
            id("fn"),
            comment("// note"),
            id("f"),
            Token::new("whitespace", "  "),
            id("("),
            id(")"),
        ];
        assert_eq!(normalize(&plain), normalize(&with_comment));
        assert_eq!(body_hash(&plain), body_hash(&with_comment));
    }

    #[test]
    fn whitespace_inside_literals_is_semantic() {
        let space = vec![Token::new("string_content", " ")];
        assert_eq!(normalize(&space).len(), 1);
        assert_ne!(body_hash(&space), body_hash(&[]));
    }

    #[test]
    fn literals_are_semantic() {
        let one = vec![id("x"), Token::new("integer", "1")];
        let two = vec![id("x"), Token::new("integer", "2")];
        assert_ne!(normalize(&one), normalize(&two));
        assert_ne!(body_hash(&one), body_hash(&two));
    }

    #[test]
    fn token_boundaries_do_not_collide_on_nul() {
        let one = vec![Token::new("a", "b\0\0c")];
        let two = vec![Token::new("a", "b"), Token::new("", "c")];
        assert_ne!(body_hash(&one), body_hash(&two));
    }

    #[test]
    fn content_hash_uses_both_hashes() {
        let fixed_body = content_hash("a", "b");
        assert_eq!(fixed_body, content_hash("a", "b"));
        assert_ne!(fixed_body, content_hash("c", "b"));
        assert_ne!(fixed_body, content_hash("a", "c"));
    }
}
