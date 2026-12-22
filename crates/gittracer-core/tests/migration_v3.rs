use gittracer_core::db::migrations::{apply_migrations_up_to, CURRENT_SCHEMA_VERSION};
use gittracer_core::db::open_read_write_and_migrate;
use rusqlite::{params, Connection};
use tempfile::TempDir;

#[test]
fn migration_v2_to_v3_preserves_records_seeds_path_history_and_allows_rename() {
    let tmp = TempDir::new().expect("temp dir");
    let db_path = tmp.path().join("index.db");

    // 1. Build a real v2 SQLite database populated with SPEC-002 data
    {
        let mut conn = Connection::open(&db_path).expect("open v2 db");
        conn.execute_batch("PRAGMA foreign_keys = ON;")
            .expect("fk on");
        let v = apply_migrations_up_to(&mut conn, &db_path, 2).expect("apply v2");
        assert_eq!(v, 2);

        conn.execute(
            "INSERT INTO repositories (id, root_path, created_at, last_indexed_commit, index_version) VALUES (?1, ?2, ?3, ?4, 2);",
            params!["repo-1", "/tmp/repo", "2026-01-01T00:00:00Z", "1111111111111111111111111111111111111111"],
        )
        .expect("insert repo");

        conn.execute(
            "INSERT INTO commits (repo_id, hash, author_name, author_email, authored_at, message_subject, message_body, parent_hashes_json, is_merge) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0);",
            params![
                "repo-1",
                "1111111111111111111111111111111111111111",
                "Ada",
                "ada@example.com",
                "2026-01-01T00:00:00Z",
                "init",
                "",
                "[]"
            ],
        )
        .expect("insert commit");

        conn.execute(
            "INSERT INTO files (file_id, repo_id, current_path, first_seen_commit, last_seen_commit) VALUES (?1, ?2, ?3, ?4, ?5);",
            params![
                "f-legacy0000000001",
                "repo-1",
                "src/old.txt",
                "1111111111111111111111111111111111111111",
                "1111111111111111111111111111111111111111"
            ],
        )
        .expect("insert file");

        conn.execute(
            "INSERT INTO commit_files (commit_hash, file_id, path_at_commit, change_type, diff_summary) VALUES (?1, ?2, ?3, 'add', NULL);",
            params![
                "1111111111111111111111111111111111111111",
                "f-legacy0000000001",
                "src/old.txt"
            ],
        )
        .expect("insert commit_file");
    }

    // 2. Upgrade v2 -> v3 via standard Core migration entrypoint
    let (conn, upgraded_version) =
        open_read_write_and_migrate(&db_path, false).expect("migrate v2 -> v3");
    assert_eq!(upgraded_version, CURRENT_SCHEMA_VERSION);
    assert_eq!(upgraded_version, 3);

    // 3. Existing commit and file are preserved with is_deleted = 0
    let (cur_path, is_del): (String, i64) = conn
        .query_row(
            "SELECT current_path, is_deleted FROM files WHERE file_id = 'f-legacy0000000001';",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .expect("read migrated file");
    assert_eq!(cur_path, "src/old.txt");
    assert_eq!(is_del, 0);

    // 4. file_path_history was seeded for existing file
    let (hist_path, start_c, end_c): (String, String, Option<String>) = conn
        .query_row(
            "SELECT path, start_commit, end_commit FROM file_path_history WHERE file_id = 'f-legacy0000000001';",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .expect("read seeded interval");
    assert_eq!(hist_path, "src/old.txt");
    assert_eq!(start_c, "1111111111111111111111111111111111111111");
    assert!(end_c.is_none());

    // 5. New `rename` change_type and `old_path_at_commit` are accepted
    conn.execute(
        "INSERT INTO commits (repo_id, hash, author_name, author_email, authored_at, message_subject, message_body, parent_hashes_json, is_merge) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0);",
        params![
            "repo-1",
            "2222222222222222222222222222222222222222",
            "Ada",
            "ada@example.com",
            "2026-01-02T00:00:00Z",
            "rename file",
            "",
            "[\"1111111111111111111111111111111111111111\"]"
        ],
    )
    .expect("insert c2");
    conn.execute(
        "INSERT INTO commit_files (commit_hash, file_id, path_at_commit, old_path_at_commit, change_type, diff_summary) VALUES (?1, ?2, ?3, ?4, 'rename', NULL);",
        params![
            "2222222222222222222222222222222222222222",
            "f-legacy0000000001",
            "src/new.txt",
            "src/old.txt"
        ],
    )
    .expect("insert rename commit_file");

    // 6. Foreign key integrity check passes with 0 violations
    let fk_violations: i64 = conn
        .query_row("SELECT COUNT(*) FROM pragma_foreign_key_check;", [], |r| {
            r.get(0)
        })
        .expect("fk check");
    assert_eq!(fk_violations, 0);
}
