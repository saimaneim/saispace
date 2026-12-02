// `toml::de::Error` is larger on Windows, which trips the platform-size hint
// for every function returning RulesResult. Boxing the public error would be a
// breaking change for a lint that points at platform ABI, not at this code.
#![allow(clippy::result_large_err)]

mod contrast;
mod crossfile;
mod css;
mod csscheck;
mod ctx;
mod element;
mod engine;
mod error;
mod expr;
mod links;
mod markup;
mod model;
mod store;

pub use engine::{Engine, Finding, Report};
pub use error::{RulesError, RulesResult};
pub use links::{
    DriftInput, LINKS_DIR, LinkDef, LinkFinding, drift_inputs, evaluate, fix, links_dir,
    load_links, watchers,
};
pub use model::{
    AncestorFilter, Check, ChildValues, ColorPair, Compare, ContrastCheck, ContrastUnits, Distinct,
    ElementCheck, Relation, RuleDef, Scope, Severity, SiblingBackground, SymbolUse,
};
pub use store::{
    LEGACY_RULES_DIR, RULES_DIR, find_root, load_rules, remove_rule, rules_dir, write_rule,
};
