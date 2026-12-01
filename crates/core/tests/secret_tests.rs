use saispace_core::{CoreError, Db, GrantStatus, Vault};

async fn setup() -> (tempfile::TempDir, Db, Vault) {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(&dir.path().join("s.db")).await.unwrap();
    let vault = Vault::open(&dir.path().join("vault.key")).unwrap();
    (dir, db, vault)
}

#[tokio::test]
async fn secret_requires_approval_before_reveal() {
    let (_dir, db, vault) = setup().await;
    db.set_secret(&vault, "GITHUB_TOKEN", "ghp_abc", "token")
        .await
        .unwrap();

    let err = db
        .reveal_secret(&vault, "GITHUB_TOKEN", "claude")
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        CoreError::SecretAccess {
            status: "pending",
            ..
        }
    ));

    let grants = db.list_secret_grants().await.unwrap();
    assert_eq!(grants.len(), 1);
    assert_eq!(grants[0].status, GrantStatus::Pending);

    db.decide_secret_grant(grants[0].id, true).await.unwrap();
    assert_eq!(
        db.reveal_secret(&vault, "GITHUB_TOKEN", "claude")
            .await
            .unwrap(),
        "ghp_abc"
    );

    let other = db
        .reveal_secret(&vault, "GITHUB_TOKEN", "opencode")
        .await
        .unwrap_err();
    assert!(matches!(other, CoreError::SecretAccess { .. }));

    db.decide_secret_grant(grants[0].id, false).await.unwrap();
    let denied = db
        .reveal_secret(&vault, "GITHUB_TOKEN", "claude")
        .await
        .unwrap_err();
    assert!(matches!(
        denied,
        CoreError::SecretAccess {
            status: "denied",
            ..
        }
    ));
}

#[tokio::test]
async fn secret_values_are_encrypted_and_updatable() {
    let (dir, db, vault) = setup().await;
    db.set_secret(&vault, "API_KEY", "first-value", "desc")
        .await
        .unwrap();
    let meta = db
        .set_secret(&vault, "API_KEY", "second-value", "")
        .await
        .unwrap();
    assert_eq!(meta.description, "desc");
    assert_eq!(db.list_secrets().await.unwrap().len(), 1);

    let raw: Vec<u8> = sqlx::query_scalar("SELECT ciphertext FROM secrets")
        .fetch_one(db.pool())
        .await
        .unwrap();
    assert!(!raw.windows(12).any(|w| w == b"second-value"));

    let grant = db
        .request_secret_access("API_KEY", "claude", "deploy")
        .await
        .unwrap();
    assert_eq!(grant.reason, "deploy");
    db.decide_secret_grant(grant.id, true).await.unwrap();
    let reopened = Vault::open(&dir.path().join("vault.key")).unwrap();
    assert_eq!(
        db.reveal_secret(&reopened, "API_KEY", "claude")
            .await
            .unwrap(),
        "second-value"
    );

    let foreign = Vault::open(&dir.path().join("other.key")).unwrap();
    assert!(
        db.reveal_secret(&foreign, "API_KEY", "claude")
            .await
            .is_err()
    );

    assert!(db.set_secret(&vault, "bad name", "x", "").await.is_err());
    assert!(db.set_secret(&vault, "EMPTY", "", "").await.is_err());

    db.delete_secret("API_KEY").await.unwrap();
    assert_eq!(db.list_secret_grants().await.unwrap().len(), 0);
}

#[tokio::test]
async fn vault_keeps_a_private_key_and_reuses_no_nonce() {
    let dir = tempfile::tempdir().unwrap();
    let key_path = dir.path().join("vault.key");
    let vault = Vault::open(&key_path).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(&key_path).unwrap().permissions().mode() & 0o777;
        assert_eq!(
            mode, 0o600,
            "the vault key must be readable only by its owner"
        );
    }

    let db = Db::open(&dir.path().join("s.db")).await.unwrap();
    db.set_secret(&vault, "FIRST_TOKEN", "same-value", "")
        .await
        .unwrap();
    db.set_secret(&vault, "SECOND_TOKEN", "same-value", "")
        .await
        .unwrap();

    let rows: Vec<(String, Vec<u8>)> =
        sqlx::query_as("SELECT name, ciphertext FROM secrets ORDER BY name")
            .fetch_all(db.pool())
            .await
            .unwrap();
    assert_eq!(rows.len(), 2);
    assert_ne!(
        rows[0].1, rows[1].1,
        "the same value encrypted twice must not produce the same bytes"
    );

    for name in ["FIRST_TOKEN", "SECOND_TOKEN"] {
        let grant = db.request_secret_access(name, "claude", "").await.unwrap();
        db.decide_secret_grant(grant.id, true).await.unwrap();
    }
    assert_eq!(
        db.reveal_secret(&vault, "FIRST_TOKEN", "claude")
            .await
            .unwrap(),
        "same-value"
    );

    let mut tampered = rows[0].1.clone();
    tampered[0] ^= 0xff;
    sqlx::query("UPDATE secrets SET ciphertext = ?1 WHERE name = 'FIRST_TOKEN'")
        .bind(tampered)
        .execute(db.pool())
        .await
        .unwrap();
    assert!(
        db.reveal_secret(&vault, "FIRST_TOKEN", "claude")
            .await
            .is_err(),
        "a modified ciphertext must fail instead of returning garbage"
    );
    assert_eq!(
        db.reveal_secret(&vault, "SECOND_TOKEN", "claude")
            .await
            .unwrap(),
        "same-value"
    );
}

#[tokio::test]
async fn sync_export_never_carries_a_secret() {
    let (dir, db, vault) = setup().await;
    let repo = dir.path().join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    let project = db
        .create_project(saispace_core::CreateProjectInput {
            name: "app".to_string(),
            path: repo.display().to_string(),
        })
        .await
        .unwrap();
    db.save_memory(saispace_core::SaveMemoryInput {
        project_id: Some(project.id),
        project_name: None,
        kind: saispace_core::MemoryKind::Note,
        title: "Deploy notes".to_string(),
        content: "The staging token lives in the vault, never in a note.".to_string(),
        topic_key: None,
    })
    .await
    .unwrap();
    db.set_secret(&vault, "STAGING_TOKEN", "stg-very-secret", "")
        .await
        .unwrap();

    let out = dir.path().join("sync");
    let counts = db.sync_export(&project, &out).await.unwrap();
    assert_eq!(counts.memories, 1, "{counts:?}");
    let mut text = String::new();
    for entry in std::fs::read_dir(&out).unwrap() {
        let path = entry.unwrap().path();
        if !path.is_file() {
            continue;
        }
        let mut body = String::new();
        let mut decoder = flate2::read::GzDecoder::new(std::fs::File::open(&path).unwrap());
        std::io::Read::read_to_string(&mut decoder, &mut body).unwrap_or(0);
        text.push_str(&body);
    }
    assert!(!text.contains("stg-very-secret"), "export leaked a secret");
    assert!(
        !text.contains("STAGING_TOKEN"),
        "export leaked a secret name"
    );
    assert!(
        text.contains("Deploy notes"),
        "the memory was still exported: {text}"
    );
}
