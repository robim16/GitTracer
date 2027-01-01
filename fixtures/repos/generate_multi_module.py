#!/usr/bin/env python3
"""Deterministic generator for the `multi-module` fixture repository (`SPEC-007`)."""

from __future__ import annotations

import argparse
import json
import os
import shutil
import stat
import subprocess
import sys
from pathlib import Path

DEFAULT_BRANCH = "main"

ALICE_NAME = "Alice Rivera"
ALICE_EMAIL = "alice@gittracer.dev"
ALICE_EMAIL_MIXED = "Alice@GitTracer.dev"
ALICE_ALT_EMAIL = "alice.alt@external.dev"

BOB_NAME = "Bob Chen"
BOB_EMAIL = "bob@gittracer.dev"

CAROL_NAME = "Carol Diaz"
CAROL_EMAIL = "carol@example.org"


def _remove_readonly(func, path: str, _exc_info) -> None:
    os.chmod(path, stat.S_IWRITE)
    func(path)


def _clean_dir(path: Path) -> None:
    if path.exists():
        shutil.rmtree(path, onerror=_remove_readonly)
    path.mkdir(parents=True, exist_ok=True)


def _base_git_env() -> dict[str, str]:
    env = dict(os.environ)
    for key in list(env):
        if key.startswith("GIT_"):
            del env[key]
    env["GIT_CONFIG_NOSYSTEM"] = "1"
    env["GIT_CONFIG_GLOBAL"] = os.devnull
    env["GIT_TERMINAL_PROMPT"] = "0"
    env["LC_ALL"] = "C"
    return env


def _run_git(
    repo_dir: Path,
    args: list[str],
    *,
    env_overrides: dict[str, str] | None = None,
) -> str:
    env = _base_git_env()
    if env_overrides:
        env.update(env_overrides)
    proc = subprocess.run(
        ["git", *args],
        cwd=str(repo_dir),
        env=env,
        capture_output=True,
        text=True,
        encoding="utf-8",
        check=False,
    )
    if proc.returncode != 0:
        raise RuntimeError(
            f"git {' '.join(args)} failed ({proc.returncode}): {proc.stderr.strip()}"
        )
    return proc.stdout.strip()


def _commit_env(author_name: str, author_email: str, timestamp_utc: str) -> dict[str, str]:
    return {
        "GIT_AUTHOR_NAME": author_name,
        "GIT_AUTHOR_EMAIL": author_email,
        "GIT_AUTHOR_DATE": timestamp_utc,
        "GIT_COMMITTER_NAME": author_name,
        "GIT_COMMITTER_EMAIL": author_email,
        "GIT_COMMITTER_DATE": timestamp_utc,
    }


def _write_lf(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(text.encode("utf-8"))


def _commit_staged(
    repo_dir: Path,
    message: str,
    author_name: str,
    author_email: str,
    timestamp_utc: str,
) -> dict[str, object]:
    _run_git(
        repo_dir,
        ["commit", "--no-gpg-sign", "-m", message],
        env_overrides=_commit_env(author_name, author_email, timestamp_utc),
    )
    commit_hash = _run_git(repo_dir, ["rev-parse", "HEAD"])
    parents_raw = _run_git(repo_dir, ["show", "-s", "--format=%P", "HEAD"])
    parents = parents_raw.split() if parents_raw else []
    return {
        "hash": commit_hash,
        "author_name": author_name,
        "author_email": author_email,
        "message": message,
        "timestamp_utc": timestamp_utc,
        "parents": parents,
        "is_merge": len(parents) > 1,
    }


def generate_multi_module(target_dir: Path) -> dict[str, object]:
    """Create a deterministic `multi-module` repository at `target_dir`."""
    _clean_dir(target_dir)
    _run_git(target_dir, ["init"])
    _run_git(target_dir, ["symbolic-ref", "HEAD", f"refs/heads/{DEFAULT_BRANCH}"])
    _run_git(target_dir, ["config", "core.autocrlf", "false"])
    _run_git(target_dir, ["config", "core.eol", "lf"])
    _run_git(target_dir, ["config", "commit.gpgsign", "false"])
    _run_git(target_dir, ["config", "tag.gpgsign", "false"])
    _run_git(target_dir, ["config", "user.name", ALICE_NAME])
    _run_git(target_dir, ["config", "user.email", ALICE_EMAIL])

    recorded: list[dict[str, object]] = []

    tokens_v1 = "\n".join(
        [
            "pub struct TokenClaims {",
            "    pub subject: String,",
            "    pub issuer: String,",
            "    pub expires_at: i64,",
            "    pub scope: String,",
            "}",
            "",
            "pub fn validate_token(claims: &TokenClaims, now: i64) -> bool {",
            "    !claims.subject.is_empty() && claims.expires_at > now",
            "}",
            "",
            "pub fn is_expired(claims: &TokenClaims, now: i64) -> bool {",
            "    claims.expires_at <= now",
            "}",
            "",
        ]
    )
    tokens_v2 = tokens_v1 + "pub fn has_scope(claims: &TokenClaims, needed: &str) -> bool {\n    claims.scope == needed\n}\n"
    tokens_v3 = tokens_v2 + "// moved into crates/billing to share invoice token validation\n"
    tokens_v4 = tokens_v3 + "pub fn billing_scope(claims: &TokenClaims) -> bool {\n    has_scope(claims, \"billing\")\n}\n"

    # C1: root files
    _write_lf(target_dir / "README.md", "# Multi-Module Fixture\n\nRoot documentation.\n")
    _write_lf(
        target_dir / "Cargo.toml",
        "[workspace]\nmembers = [\"crates/auth\", \"crates/billing\"]\n",
    )
    _run_git(target_dir, ["add", "README.md", "Cargo.toml"])
    c1 = _commit_staged(
        target_dir,
        "chore: bootstrap workspace root files",
        ALICE_NAME,
        ALICE_EMAIL,
        "2026-04-01T10:00:00Z",
    )
    recorded.append(c1)

    # C2: crates/auth initial files
    _write_lf(
        target_dir / "crates/auth/src/lib.rs",
        "pub mod tokens;\n\npub fn auth_version() -> u32 {\n    1\n}\n",
    )
    _write_lf(target_dir / "crates/auth/src/tokens.rs", tokens_v1)
    _run_git(target_dir, ["add", "crates/auth/src/lib.rs", "crates/auth/src/tokens.rs"])
    c2 = _commit_staged(
        target_dir,
        "feat(auth): add token validation module",
        ALICE_NAME,
        ALICE_EMAIL,
        "2026-04-02T10:00:00Z",
    )
    recorded.append(c2)

    # C3: mixed-case email from Alice on crates/auth (clusters with C2)
    _write_lf(target_dir / "crates/auth/src/tokens.rs", tokens_v2)
    _run_git(target_dir, ["add", "crates/auth/src/tokens.rs"])
    c3 = _commit_staged(
        target_dir,
        "feat(auth): add scope validation helper",
        ALICE_NAME,
        ALICE_EMAIL_MIXED,
        "2026-04-03T10:00:00Z",
    )
    recorded.append(c3)

    # C4: crates/billing initial files
    _write_lf(
        target_dir / "crates/billing/src/lib.rs",
        "pub mod ledger;\n\npub fn billing_version() -> u32 {\n    1\n}\n",
    )
    _write_lf(
        target_dir / "crates/billing/src/ledger.rs",
        "pub fn balance_cents(entries: &[i64]) -> i64 {\n    entries.iter().sum()\n}\n",
    )
    _run_git(target_dir, ["add", "crates/billing/src/lib.rs", "crates/billing/src/ledger.rs"])
    c4 = _commit_staged(
        target_dir,
        "feat(billing): initialize billing ledger",
        BOB_NAME,
        BOB_EMAIL,
        "2026-04-05T10:00:00Z",
    )
    recorded.append(c4)

    # C5: cross-module commit touching crates/auth and crates/billing
    _write_lf(
        target_dir / "crates/auth/src/lib.rs",
        "pub mod tokens;\n\npub fn auth_version() -> u32 {\n    2\n}\n",
    )
    _write_lf(
        target_dir / "crates/billing/src/lib.rs",
        "pub mod ledger;\n\npub fn billing_version() -> u32 {\n    2\n}\n",
    )
    _run_git(target_dir, ["add", "crates/auth/src/lib.rs", "crates/billing/src/lib.rs"])
    c5 = _commit_staged(
        target_dir,
        "feat: align auth and billing interface version",
        BOB_NAME,
        BOB_EMAIL,
        "2026-04-06T10:00:00Z",
    )
    recorded.append(c5)

    # C6: docs first-level module
    _write_lf(
        target_dir / "docs/architecture.md",
        "# Architecture\n\nOverview of auth and billing modules.\n",
    )
    _run_git(target_dir, ["add", "docs/architecture.md"])
    c6 = _commit_staged(
        target_dir,
        "docs: add architecture overview",
        CAROL_NAME,
        CAROL_EMAIL,
        "2026-04-08T10:00:00Z",
    )
    recorded.append(c6)

    # C7: cross-module commit touching root and docs, using Alice's distinct secondary email
    _write_lf(
        target_dir / "README.md",
        "# Multi-Module Fixture\n\nSee docs/architecture.md for details.\n",
    )
    _write_lf(
        target_dir / "docs/architecture.md",
        "# Architecture\n\nOverview of auth, billing, and root workspace.\n",
    )
    _run_git(target_dir, ["add", "README.md", "docs/architecture.md"])
    c7 = _commit_staged(
        target_dir,
        "docs: link architecture guide from root README",
        ALICE_NAME,
        ALICE_ALT_EMAIL,
        "2026-04-09T10:00:00Z",
    )
    recorded.append(c7)

    # C8: inter-module rename crates/auth/src/tokens.rs -> crates/billing/src/tokens.rs
    _run_git(
        target_dir,
        ["mv", "crates/auth/src/tokens.rs", "crates/billing/src/tokens.rs"],
    )
    _write_lf(target_dir / "crates/billing/src/tokens.rs", tokens_v3)
    _run_git(target_dir, ["add", "crates/billing/src/tokens.rs"])
    c8 = _commit_staged(
        target_dir,
        "refactor(billing): move token validation from auth to billing",
        BOB_NAME,
        BOB_EMAIL,
        "2026-04-20T10:00:00Z",
    )
    recorded.append(c8)

    # C9: follow-up edit in crates/billing/src/tokens.rs (clusters with C8)
    _write_lf(target_dir / "crates/billing/src/tokens.rs", tokens_v4)
    _run_git(target_dir, ["add", "crates/billing/src/tokens.rs"])
    c9 = _commit_staged(
        target_dir,
        "feat(billing): add billing scope check",
        BOB_NAME,
        BOB_EMAIL,
        "2026-04-22T10:00:00Z",
    )
    recorded.append(c9)

    # C10: isolated docs commit (>7 days after C7)
    _write_lf(
        target_dir / "docs/architecture.md",
        "# Architecture\n\nUpdated after token migration to billing.\n",
    )
    _run_git(target_dir, ["add", "docs/architecture.md"])
    c10 = _commit_staged(
        target_dir,
        "docs: record token migration to billing",
        CAROL_NAME,
        CAROL_EMAIL,
        "2026-04-25T10:00:00Z",
    )
    recorded.append(c10)

    return {
        "fixture": "multi-module",
        "branch": DEFAULT_BRANCH,
        "expected_modules": [
            {"name": "crates/auth", "path_prefix": "crates/auth/", "is_root": False, "source": "heuristic"},
            {"name": "crates/billing", "path_prefix": "crates/billing/", "is_root": False, "source": "heuristic"},
            {"name": "docs", "path_prefix": "docs/", "is_root": False, "source": "heuristic"},
            {"name": "root", "path_prefix": "", "is_root": True, "source": "root"},
        ],
        "cross_module_commits": [
            {
                "hash": c5["hash"],
                "touched_modules": ["crates/auth", "crates/billing"],
            },
            {
                "hash": c7["hash"],
                "touched_modules": ["docs", "root"],
            },
        ],
        "inter_module_rename": {
            "commit_hash": c8["hash"],
            "old_path": "crates/auth/src/tokens.rs",
            "new_path": "crates/billing/src/tokens.rs",
            "source_module": "crates/auth",
            "destination_module": "crates/billing",
        },
        "expected_clusters": {
            "crates/auth": [[c2["hash"], c3["hash"], c5["hash"]]],
            "crates/billing": [
                [c4["hash"], c5["hash"]],
                [c8["hash"], c9["hash"]],
            ],
            "docs": [[c6["hash"], c7["hash"]]],
            "root": [],
        },
        "authors": {
            "alice_primary_email": ALICE_EMAIL,
            "alice_mixed_email_variant": ALICE_EMAIL_MIXED,
            "alice_secondary_distinct_email": ALICE_ALT_EMAIL,
            "bob_email": BOB_EMAIL,
            "carol_email": CAROL_EMAIL,
        },
        "tracked_files": [
            "Cargo.toml",
            "README.md",
            "crates/auth/src/lib.rs",
            "crates/billing/src/ledger.rs",
            "crates/billing/src/lib.rs",
            "crates/billing/src/tokens.rs",
            "docs/architecture.md",
        ],
        "commits": recorded,
        "head": recorded[-1]["hash"],
    }


def main(argv: list[str] | None = None) -> int:
    fixtures_root = Path(__file__).resolve().parent
    parser = argparse.ArgumentParser(
        description="Generate deterministic `multi-module` fixture repository."
    )
    parser.add_argument(
        "--output",
        type=Path,
        default=fixtures_root / "multi-module",
        help="Target directory for the materialized fixture repository.",
    )
    parser.add_argument(
        "--write-manifest",
        action="store_true",
        help="Write the generated manifest to multi-module.manifest.json.",
    )
    parser.add_argument(
        "--verify",
        action="store_true",
        help="Verify generated commit hashes against multi-module.manifest.json.",
    )
    parser.add_argument(
        "--json",
        action="store_true",
        help="Print resulting commit manifest JSON to stdout.",
    )
    args = parser.parse_args(argv)

    manifest_payload = generate_multi_module(args.output.resolve())
    manifest_path = fixtures_root / "multi-module.manifest.json"

    if args.write_manifest:
        manifest_path.write_bytes(
            (json.dumps(manifest_payload, indent=2, ensure_ascii=False) + "\n").encode(
                "utf-8"
            )
        )

    if args.verify:
        expected = json.loads(manifest_path.read_text(encoding="utf-8"))
        if expected != manifest_payload:
            print(
                "ERROR: generated fixture does not match multi-module.manifest.json",
                file=sys.stderr,
            )
            return 1

    if args.json:
        print(json.dumps(manifest_payload, indent=2, ensure_ascii=False))
    else:
        print(
            f"Generated deterministic fixture 'multi-module' at {args.output} "
            f"(HEAD={manifest_payload['head']})"
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
