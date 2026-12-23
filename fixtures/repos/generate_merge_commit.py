#!/usr/bin/env python3
"""Deterministic generator for the `merge-commit` fixture repository."""

from __future__ import annotations

import argparse
import json
import os
import shutil
import stat
import subprocess
import sys
from pathlib import Path

AUTHOR_NAME = "GitTracer Fixture"
AUTHOR_EMAIL = "fixture@gittracer.dev"
DEFAULT_BRANCH = "main"
FEATURE_BRANCH = "feature/payments"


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


def _commit_env(timestamp_utc: str) -> dict[str, str]:
    return {
        "GIT_AUTHOR_NAME": AUTHOR_NAME,
        "GIT_AUTHOR_EMAIL": AUTHOR_EMAIL,
        "GIT_AUTHOR_DATE": timestamp_utc,
        "GIT_COMMITTER_NAME": AUTHOR_NAME,
        "GIT_COMMITTER_EMAIL": AUTHOR_EMAIL,
        "GIT_COMMITTER_DATE": timestamp_utc,
    }


def _write_lf(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(text.encode("utf-8"))


def _commit_all(
    repo_dir: Path,
    paths: list[str],
    message: str,
    timestamp_utc: str,
) -> dict[str, object]:
    _run_git(repo_dir, ["add", *paths])
    _run_git(
        repo_dir,
        ["commit", "--no-gpg-sign", "-m", message],
        env_overrides=_commit_env(timestamp_utc),
    )
    commit_hash = _run_git(repo_dir, ["rev-parse", "HEAD"])
    parents_raw = _run_git(repo_dir, ["show", "-s", "--format=%P", "HEAD"])
    parents = parents_raw.split() if parents_raw else []
    return {
        "hash": commit_hash,
        "message": message,
        "timestamp_utc": timestamp_utc,
        "parents": parents,
        "is_merge": len(parents) > 1,
    }


def generate_merge_commit(target_dir: Path) -> list[dict[str, object]]:
    """Create a deterministic `merge-commit` repository at `target_dir`."""
    _clean_dir(target_dir)
    _run_git(target_dir, ["init"])
    _run_git(target_dir, ["symbolic-ref", "HEAD", f"refs/heads/{DEFAULT_BRANCH}"])
    _run_git(target_dir, ["config", "core.autocrlf", "false"])
    _run_git(target_dir, ["config", "core.eol", "lf"])
    _run_git(target_dir, ["config", "commit.gpgsign", "false"])
    _run_git(target_dir, ["config", "tag.gpgsign", "false"])
    _run_git(target_dir, ["config", "user.name", AUTHOR_NAME])
    _run_git(target_dir, ["config", "user.email", AUTHOR_EMAIL])

    recorded: list[dict[str, object]] = []

    # C1 (root on main)
    _write_lf(target_dir / "README.md", "# merge-commit fixture\n")
    _write_lf(target_dir / "src/core.txt", "core v1\n")
    c1 = _commit_all(
        target_dir,
        ["README.md", "src/core.txt"],
        "chore: initialize base repository",
        "2026-02-01T10:00:00Z",
    )
    recorded.append(c1)

    # C2 (main)
    _write_lf(target_dir / "src/core.txt", "core v1\ncore v2 baseline\n")
    c2 = _commit_all(
        target_dir,
        ["src/core.txt"],
        "feat: add core module baseline",
        "2026-02-02T10:00:00Z",
    )
    recorded.append(c2)

    # Branch feature/payments from C1
    _run_git(target_dir, ["checkout", "-b", FEATURE_BRANCH, str(c1["hash"])])

    # C3 (feature/payments)
    _write_lf(target_dir / "src/payments.txt", "payments draft v1\n")
    c3 = _commit_all(
        target_dir,
        ["src/payments.txt"],
        "feat: add payments draft",
        "2026-02-03T10:00:00Z",
    )
    recorded.append(c3)

    # C4 (feature/payments)
    _write_lf(
        target_dir / "src/payments.txt",
        "payments draft v1\npayments calculation refined\n",
    )
    c4 = _commit_all(
        target_dir,
        ["src/payments.txt"],
        "fix: refine payments calculation",
        "2026-02-04T10:00:00Z",
    )
    recorded.append(c4)

    # Merge feature/payments into main with --no-ff (C5)
    _run_git(target_dir, ["checkout", DEFAULT_BRANCH])
    merge_ts = "2026-02-05T10:00:00Z"
    merge_msg = f"merge: integrate {FEATURE_BRANCH} into {DEFAULT_BRANCH}"
    _run_git(
        target_dir,
        ["merge", "--no-ff", "--no-gpg-sign", "-m", merge_msg, FEATURE_BRANCH],
        env_overrides=_commit_env(merge_ts),
    )
    c5_hash = _run_git(target_dir, ["rev-parse", "HEAD"])
    c5_parents = _run_git(target_dir, ["show", "-s", "--format=%P", "HEAD"]).split()
    c5 = {
        "hash": c5_hash,
        "message": merge_msg,
        "timestamp_utc": merge_ts,
        "parents": c5_parents,
        "is_merge": len(c5_parents) > 1,
    }
    recorded.append(c5)

    # C6 (main post-merge)
    _write_lf(
        target_dir / "README.md",
        "# merge-commit fixture\n\nIntegrated payments module.\n",
    )
    c6 = _commit_all(
        target_dir,
        ["README.md"],
        "docs: document merged architecture",
        "2026-02-06T10:00:00Z",
    )
    recorded.append(c6)

    return recorded


def main(argv: list[str] | None = None) -> int:
    fixtures_root = Path(__file__).resolve().parent
    parser = argparse.ArgumentParser(
        description="Generate deterministic `merge-commit` fixture repository."
    )
    parser.add_argument(
        "--output",
        type=Path,
        default=fixtures_root / "merge-commit",
        help="Target directory for the materialized fixture repository.",
    )
    parser.add_argument(
        "--verify",
        action="store_true",
        help="Verify generated commit hashes against merge-commit.manifest.json.",
    )
    parser.add_argument(
        "--json",
        action="store_true",
        help="Print resulting commit manifest JSON to stdout.",
    )
    args = parser.parse_args(argv)

    commits = generate_merge_commit(args.output.resolve())
    manifest_payload = {
        "fixture": "merge-commit",
        "branch": DEFAULT_BRANCH,
        "feature_branch": FEATURE_BRANCH,
        "author_name": AUTHOR_NAME,
        "author_email": AUTHOR_EMAIL,
        "tracked_files": ["README.md", "src/core.txt", "src/payments.txt"],
        "commits": commits,
        "head": commits[-1]["hash"],
    }

    if args.verify:
        manifest_path = fixtures_root / "merge-commit.manifest.json"
        expected = json.loads(manifest_path.read_text(encoding="utf-8"))
        if expected != manifest_payload:
            print(
                "ERROR: generated fixture does not match merge-commit.manifest.json",
                file=sys.stderr,
            )
            return 1

    if args.json:
        print(json.dumps(manifest_payload, indent=2, ensure_ascii=False))
    else:
        print(
            f"Generated deterministic fixture 'merge-commit' at {args.output} "
            f"(HEAD={commits[-1]['hash']})"
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
