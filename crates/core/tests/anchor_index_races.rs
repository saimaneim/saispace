mod support;

use saispace_core::anchor::Lang;
use saispace_core::db::symbol_anchors::ParsedFile;
use support::{Repo, db};

#[tokio::test]
async fn index_files_reports_files_that_disappeared_but_not_changed_ones() {
    let repo = Repo::new();
    repo.write("src/gone.rs", "fn gone() {}\n");
    repo.write("src/changed.rs", "fn changed() {}\n");
    let database = db().await;
    repo.remove("src/gone.rs");

    let gone = ParsedFile {
        file_path: "src/gone.rs".to_string(),
        lang: Lang::Rust,
        symbols: Vec::new(),
        blob_sha: "old".to_string(),
    };
    let changed = ParsedFile {
        file_path: "src/changed.rs".to_string(),
        lang: Lang::Rust,
        symbols: Vec::new(),
        blob_sha: "not-the-file".to_string(),
    };
    let (_, _, stored, vanished) = database
        .index_files(
            &saispace_core::db::memory_anchors::root_key(repo.path()),
            repo.path(),
            &[gone, changed],
            None,
        )
        .await
        .expect("index files");
    assert_eq!(stored, 0);
    assert_eq!(vanished, vec!["src/gone.rs".to_string()]);
}
