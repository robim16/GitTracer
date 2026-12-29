use gittracer_core::db::migrations::{apply_migrations_up_to, CURRENT_SCHEMA_VERSION};
use gittracer_core::db::open_read_write_and_migrate;
use rusqlite::{params, Connection};
use tempfile::TempDir;

#[test]
fn migration_v3_to_v4_preserves_all_lineage_rows_and_adds_vector_tables() {
    let tmp = TempDir::new().expect("temp dir");
    let db_path = tmp.path().join("index.db");

    // 1. Seed a real v3 SQLite database with commits, files, renames, and path history
    {
        let mut conn = Connection::open(&db_path).expect("open v3 db");
        conn.execute_batch("PRAGMA foreign_keys = ON;")
            .expect("fk on");
        let v = apply_migrations_up_to(&mut conn, &db_path, 3).expect("apply v3");
        assert_eq!(v, 3);

        conn.execute(
            "INSERT INTO repositories (id, root_path, created_at, last_indexed_commit, index_version) VALUES (?1, ?2, ?3, ?4, 3);",
            params!["repo-v3", "/tmp/repo-v3", "2026-01-01T00:00:00Z", "2222222222222222222222222222222222222222"],
        )
        .expect("insert repo");

        conn.execute(
            "INSERT INTO commits (repo_id, hash, author_name, author_email, authored_at, message_subject, message_body, parent_hashes_json, is_merge) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0);",
            params![
                "repo-v3",
                "1111111111111111111111111111111111111111",
                "Ada",
                "ada@example.com",
                "2026-01-01T00:00:00Z",
                "init auth module",
                "",
                "[]"
            ],
        )
        .expect("insert c1");

        conn.execute(
            "INSERT INTO commits (repo_id, hash, author_name, author_email, authored_at, message_subject, message_body, parent_hashes_json, is_merge) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0);",
            params![
                "repo-v3",
                "2222222222222222222222222222222222222222",
                "Ada",
                "ada@example.com",
                "2026-01-02T00:00:00Z",
                "rename auth module",
                "",
                "[\"1111111111111111111111111111111111111111\"]"
            ],
        )
        .expect("insert c2");

        conn.execute(
            "INSERT INTO files (file_id, repo_id, current_path, first_seen_commit, last_seen_commit, is_deleted) VALUES (?1, ?2, ?3, ?4, ?5, 0);",
            params![
                "f-auth000000000001",
                "repo-v3",
                "src/auth/session.rs",
                "1111111111111111111111111111111111111111",
                "2222222222222222222222222222222222222222"
            ],
        )
        .expect("insert file");

        conn.execute(
            "INSERT INTO commit_files (commit_hash, file_id, path_at_commit, old_path_at_commit, change_type, diff_summary) VALUES (?1, ?2, ?3, NULL, 'add', NULL);",
            params!["1111111111111111111111111111111111111111", "f-auth000000000001", "src/auth.rs"],
        )
        .expect("insert cf1");

        conn.execute(
            "INSERT INTO commit_files (commit_hash, file_id, path_at_commit, old_path_at_commit, change_type, diff_summary) VALUES (?1, ?2, ?3, ?4, 'rename', NULL);",
            params![
                "2222222222222222222222222222222222222222",
                "f-auth000000000001",
                "src/auth/session.rs",
                "src/auth.rs"
            ],
        )
        .expect("insert cf2");

        conn.execute(
            "INSERT INTO file_path_history (repo_id, file_id, path, start_commit, end_commit) VALUES (?1, ?2, ?3, ?4, ?5);",
            params![
                "repo-v3",
                "f-auth000000000001",
                "src/auth.rs",
                "1111111111111111111111111111111111111111",
                "2222222222222222222222222222222222222222"
            ],
        )
        .expect("insert fph1");

        conn.execute(
            "INSERT INTO file_path_history (repo_id, file_id, path, start_commit, end_commit) VALUES (?1, ?2, ?3, ?4, NULL);",
            params![
                "repo-v3",
                "f-auth000000000001",
                "src/auth/session.rs",
                "2222222222222222222222222222222222222222"
            ],
        )
        .expect("insert fph2");
    }

    // 2. Migrate v3 -> v4 via Core entrypoint
    let (conn, upgraded) = open_read_write_and_migrate(&db_path, false).expect("migrate v3 -> v4");
    assert_eq!(upgraded, CURRENT_SCHEMA_VERSION);
    assert_eq!(upgraded, 4);

    // 3. Confirm 100% of relational & lineage records remain intact
    for (table, expected) in [
        ("commits", 2_i64),
        ("files", 1_i64),
        ("commit_files", 2_i64),
        ("file_path_history", 2_i64),
    ] {
        let count: i64 = conn
            .query_row(&format!("SELECT COUNT(*) FROM {table};"), [], |r| r.get(0))
            .expect("count table");
        assert_eq!(count, expected, "table {table} row count changed");
    }

    let repo_ver: u32 = conn
        .query_row(
            "SELECT index_version FROM repositories WHERE id = 'repo-v3';",
            [],
            |r| r.get(0),
        )
        .expect("read index_version");
    assert_eq!(repo_ver, 4);

    // 4. Confirm new v4 tables exist and enforce foreign keys cleanly
    for table in ["vector_index_meta", "embeddings", "embedding_cache"] {
        let exists: bool = conn
            .query_row(
                "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type = 'table' AND name = ?1;",
                [table],
                |r| r.get(0),
            )
            .expect("check table exists");
        assert!(exists, "missing v4 table '{table}'");
    }

    let fk_violations: i64 = conn
        .query_row("SELECT COUNT(*) FROM pragma_foreign_key_check;", [], |r| {
            r.get(0)
        })
        .expect("fk check");
    assert_eq!(fk_violations, 0);
}
