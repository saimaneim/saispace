use proptest::prelude::*;
use proptest::test_runner::RngSeed;
use saispace_core::anchor::{Token, body_hash, normalize};

fn arb_token() -> impl Strategy<Value = Token> {
    prop_oneof![
        "[a-zA-Z_][a-zA-Z0-9_]{0,8}".prop_map(|text| Token::new("identifier", text)),
        (0_u32..100).prop_map(|value| Token::new("integer_literal", value.to_string())),
        prop::sample::select(&["(", ")", "{", "}", ";", "+", "-", "="])
            .prop_map(|text| Token::new("punctuation", text)),
        "[^\\n]{0,10}".prop_map(|text| Token::new("line_comment", format!("// {text}"))),
        prop::sample::select(&[" ", "\n", "\t"]).prop_map(|text| Token::new("whitespace", text)),
    ]
}

fn arb_tokens() -> impl Strategy<Value = Vec<Token>> {
    prop::collection::vec(arb_token(), 0..20)
}

fn arb_ignorable() -> impl Strategy<Value = Vec<Token>> {
    prop::collection::vec(
        prop_oneof![
            "[^\\n]{0,8}".prop_map(|text| Token::new("line_comment", format!("// {text}"))),
            prop::sample::select(&[" ", "\n", "\t"])
                .prop_map(|text| Token::new("whitespace", text)),
        ],
        0..8,
    )
}

fn insert_at(mut base: Vec<Token>, at: usize, extra: Vec<Token>) -> Vec<Token> {
    let at = at.min(base.len());
    base.splice(at..at, extra);
    base
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 1000,
        rng_seed: RngSeed::Fixed(0x5A1_5FACE),
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn determinism(a in arb_tokens()) {
        prop_assert_eq!(normalize(&a), normalize(&a));
    }

    #[test]
    fn idempotence(a in arb_tokens()) {
        let once = normalize(&a);
        prop_assert_eq!(normalize(&once), once);
    }

    #[test]
    fn comments_and_whitespace_do_not_change_normalization(
        a in arb_tokens(),
        extra in arb_ignorable(),
        at in 0usize..25
    ) {
        let with_extra = insert_at(a.clone(), at, extra);
        prop_assert_eq!(normalize(&with_extra), normalize(&a));
    }

    #[test]
    fn literals_are_sensitive(a in arb_tokens(), first in 0u32..1000, second in 0u32..1000) {
        prop_assume!(first != second);
        let mut left = a.clone();
        let mut right = a;
        left.push(Token::new("integer_literal", first.to_string()));
        right.push(Token::new("integer_literal", second.to_string()));
        prop_assert_ne!(normalize(&left), normalize(&right));
        prop_assert_ne!(body_hash(&left), body_hash(&right));
    }

    #[test]
    fn hash_matches_normalization(a in arb_tokens(), extra in arb_ignorable(), at in 0usize..25) {
        let b = insert_at(a.clone(), at, extra);
        prop_assert_eq!(normalize(&a), normalize(&b));
        prop_assert_eq!(body_hash(&a), body_hash(&b));
    }
}
