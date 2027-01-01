use gittracer_core::db::migrations::{apply_migrations_up_to, CURRENT_SCHEMA_VERSION};
use gittracer_core::db::open_read_write_and_migrate;
use rusqlite::{params, Connection};
use tempfile::TempDir;

#[test]
fn migration_v5_to_v6_preserves_existing_data_and_creates_module_tables() {
    let tmp = TempDir::new().expect("temp dir");
    let db_path = tmp.path().join("index.db");

    {
        let mut conn = Connection::open(&db_path).expect("open v5 db");
        conn.execute_batch("PRAGMA foreign_keys = ON;")
            .expect("fk on");
        let v = apply_migrations_up_to(&mut conn, &db_path, 5).expect("apply v5");
        assert_eq!(v, 5);

        conn.execute(
            "INSERT INTO repositories (id, root_path, created_at, last_indexed_commit, index_version) VALUES (?1, ?2, ?3, ?4, 5);",
            params![
                "repo-v5",
                "/tmp/repo-v5",
                "2026-04-01T00:00:00Z",
                "2222222222222222222222222222222222222222"
            ],
        )
        .expect("insert repo");

        conn.execute(
            "INSERT INTO commits (repo_id, hash, author_name, author_email, authored_at, message_subject, message_body, parent_hashes_json, is_merge) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0);",
            params![
                "repo-v5",
                "1111111111111111111111111111111111111111",
                "Alice",
                "alice@example.com",
                "2026-04-01T10:00:00Z",
                "feat: init auth",
                "",
                "[]"
            ],
        )
        .expect("insert c1");

        conn.execute(
            "INSERT INTO commits (repo_id, hash, author_name, author_email, authored_at, message_subject, message_body, parent_hashes_json, is_merge) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0);",
            params![
                "repo-v5",
                "2222222222222222222222222222222222222222",
                "Alice",
                "alice@example.com",
                "2026-04-02T10:00:00Z",
                "refactor: move auth token",
                "",
                "[\"1111111111111111111111111111111111111111\"]"
            ],
        )
        .expect("insert c2");

        conn.execute(
            "INSERT INTO files (file_id, repo_id, current_path, first_seen_commit, last_seen_commit, is_deleted) VALUES (?1, ?2, ?3, ?4, ?5, 0);",
            params![
                "f-0000000000000001",
                "repo-v5",
                "crates/billing/src/tokens.rs",
                "1111111111111111111111111111111111111111",
                "2222222222222222222222222222222222222222"
            ],
        )
        .expect("insert file");

        conn.execute(
            "INSERT INTO commit_files (commit_hash, file_id, path_at_commit, old_path_at_commit, change_type, diff_summary) VALUES (?1, ?2, ?3, NULL, 'add', '+pub fn token() {}');",
            params![
                "1111111111111111111111111111111111111111",
                "f-0000000000000001",
                "crates/auth/src/tokens.rs"
            ],
        )
        .expect("insert cf1");

        conn.execute(
            "INSERT INTO commit_files (commit_hash, file_id, path_at_commit, old_path_at_commit, change_type, diff_summary) VALUES (?1, ?2, ?3, ?4, 'rename', NULL);",
            params![
                "2222222222222222222222222222222222222222",
                "f-0000000000000001",
                "crates/billing/src/tokens.rs",
                "crates/auth/src/tokens.rs"
            ],
        )
        .expect("insert cf2");

        conn.execute(
            "INSERT INTO file_path_history (repo_id, file_id, path, start_commit, end_commit) VALUES (?1, ?2, ?3, ?4, ?5);",
            params![
                "repo-v5",
                "f-0000000000000001",
                "crates/auth/src/tokens.rs",
                "1111111111111111111111111111111111111111",
                "2222222222222222222222222222222222222222"
            ],
        )
        .expect("insert fph1");

        conn.execute(
            "INSERT INTO file_path_history (repo_id, file_id, path, start_commit, end_commit) VALUES (?1, ?2, ?3, ?4, NULL);",
            params![
                "repo-v5",
                "f-0000000000000001",
                "crates/billing/src/tokens.rs",
                "2222222222222222222222222222222222222222"
            ],
        )
        .expect("insert fph2");

        conn.execute(
            "INSERT INTO embeddings (repo_id, object_type, object_key, content_hash, provider_id, model, dims, vector_blob, created_at) VALUES (?1, 'commit_message', ?2, 'hash1', 'det', 'det-v1', 2, X'0000803F00000000', '2026-04-01T10:00:00Z');",
            params!["repo-v5", "1111111111111111111111111111111111111111"],
        )
        .expect("insert embedding");

        conn.execute(
            "INSERT INTO pending_previews (preview_id, repo_id, operation_kind, status, head_commit_hash, target_commit_hash, target_spec, snapshot_json, preview_json, created_at_utc, expires_at_utc, consumed_at_utc) VALUES ('prv-1', 'repo-v5', 'restore', 'pending', '2222', '1111', '1111', '{}', '{}', '2026-04-02T10:00:00Z', '2026-04-02T10:15:00Z', NULL);",
            [],
        )
        .expect("insert preview");
    }

    let (conn, upgraded) = open_read_write_and_migrate(&db_path, false).expect("migrate v5 -> v6");
    assert_eq!(upgraded, CURRENT_SCHEMA_VERSION);
    assert_eq!(CURRENT_SCHEMA_VERSION, 6);

    for (table, expected) in [
        ("commits", 2_i64),
        ("files", 1_i64),
        ("commit_files", 2_i64),
        ("file_path_history", 2_i64),
        ("embeddings", 1_i64),
        ("pending_previews", 1_i64),
    ] {
        let count: i64 = conn
            .query_row(&format!("SELECT COUNT(*) FROM {table};"), [], |r| r.get(0))
            .expect("count table");
        assert_eq!(count, expected, "table {table} row count changed");
    }

    let repo_ver: u32 = conn
        .query_row(
            "SELECT index_version FROM repositories WHERE id = 'repo-v5';",
            [],
            |r| r.get(0),
        )
        .expect("read index_version");
    assert_eq!(repo_ver, CURRENT_SCHEMA_VERSION);

    for table in [
        "module_index_meta",
        "modules",
        "commit_modules",
        "clusters",
        "cluster_members",
    ] {
        let exists: bool = conn
            .query_row(
                "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type = 'table' AND name = ?1;",
                [table],
                |r| r.get(0),
            )
            .expect("check table exists");
        assert!(exists, "missing v6 table '{table}'");
    }

    let fk_violations: i64 = conn
        .query_row("SELECT COUNT(*) FROM pragma_foreign_key_check;", [], |r| {
            r.get(0)
        })
        .expect("fk check");
    assert_eq!(fk_violations, 0);
}
