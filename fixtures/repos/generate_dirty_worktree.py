#!/usr/bin/env python3
"""Deterministic generator for the `dirty-worktree` fixture repository (`SPEC-006`)."""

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


def _commit_staged(
    repo_dir: Path,
    message: str,
    timestamp_utc: str,
) -> dict[str, object]:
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


def generate_dirty_worktree(target_dir: Path) -> dict[str, object]:
    """Create a deterministic `dirty-worktree` repository at `target_dir`."""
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

    # C1: initial tracked files
    _write_lf(target_dir / "src/clean.txt", "clean line 1\nclean line 2\n")
    _write_lf(target_dir / "src/extra.txt", "extra line 1\nextra line 2\n")
    _write_lf(target_dir / "src/tracked_dirty.txt", "dirty base line 1\ndirty base line 2\n")
    _write_lf(target_dir / "src/staged_file.txt", "staged base line 1\nstaged base line 2\n")
    _write_lf(target_dir / "tests/clean_test.txt", "test for clean line 1\n")
    _run_git(
        target_dir,
        [
            "add",
            "src/clean.txt",
            "src/extra.txt",
            "src/tracked_dirty.txt",
            "src/staged_file.txt",
            "tests/clean_test.txt",
        ],
    )
    c1 = _commit_staged(
        target_dir,
        "chore: initialize dirty-worktree fixture baseline",
        "2026-04-01T10:00:00Z",
    )
    recorded.append(c1)

    # C2: multi-file commit affecting clean.txt and extra.txt
    _write_lf(target_dir / "src/clean.txt", "clean line 1\nclean line 2\nclean line 3 v2\n")
    _write_lf(target_dir / "src/extra.txt", "extra line 1\nextra line 2\nextra line 3 v2\n")
    _run_git(target_dir, ["add", "src/clean.txt", "src/extra.txt"])
    c2 = _commit_staged(
        target_dir,
        "feat: update clean and extra modules",
        "2026-04-02T10:00:00Z",
    )
    recorded.append(c2)

    # C3: update tracked_dirty.txt and staged_file.txt before making them dirty
    _write_lf(
        target_dir / "src/tracked_dirty.txt",
        "dirty base line 1\ndirty base line 2\ndirty committed v2\n",
    )
    _write_lf(
        target_dir / "src/staged_file.txt",
        "staged base line 1\nstaged base line 2\nstaged committed v2\n",
    )
    _run_git(target_dir, ["add", "src/tracked_dirty.txt", "src/staged_file.txt"])
    c3 = _commit_staged(
        target_dir,
        "feat: evolve dirty and staged fixture files",
        "2026-04-03T10:00:00Z",
    )
    recorded.append(c3)

    # Leave deterministic dirty worktree state:
    # 1. Unstaged tracked modification
    _write_lf(
        target_dir / "src/tracked_dirty.txt",
        "dirty base line 1\ndirty base line 2\ndirty committed v2\nlocal unstaged edit\n",
    )
    # 2. Staged tracked modification
    _write_lf(
        target_dir / "src/staged_file.txt",
        "staged base line 1\nstaged base line 2\nstaged committed v2\nlocal staged edit\n",
    )
    _run_git(target_dir, ["add", "src/staged_file.txt"])
    # 3. Untracked file
    _write_lf(
        target_dir / "untracked_note.txt",
        "untracked local scratch note\n",
    )

    return {
        "fixture": "dirty-worktree",
        "branch": DEFAULT_BRANCH,
        "author_name": AUTHOR_NAME,
        "author_email": AUTHOR_EMAIL,
        "clean_files": [
            "src/clean.txt",
            "src/extra.txt",
            "tests/clean_test.txt",
        ],
        "dirty_state": {
            "modified_unstaged": ["src/tracked_dirty.txt"],
            "staged": ["src/staged_file.txt"],
            "untracked": ["untracked_note.txt"],
        },
        "commits": recorded,
        "head": recorded[-1]["hash"],
    }


def main(argv: list[str] | None = None) -> int:
    fixtures_root = Path(__file__).resolve().parent
    parser = argparse.ArgumentParser(
        description="Generate deterministic `dirty-worktree` fixture repository."
    )
    parser.add_argument(
        "--output",
        type=Path,
        default=fixtures_root / "dirty-worktree",
        help="Target directory for the materialized fixture repository.",
    )
    parser.add_argument(
        "--write-manifest",
        action="store_true",
        help="Write the generated manifest to dirty-worktree.manifest.json.",
    )
    parser.add_argument(
        "--verify",
        action="store_true",
        help="Verify generated commit hashes against dirty-worktree.manifest.json.",
    )
    parser.add_argument(
        "--json",
        action="store_true",
        help="Print resulting commit manifest JSON to stdout.",
    )
    args = parser.parse_args(argv)

    manifest_payload = generate_dirty_worktree(args.output.resolve())
    manifest_path = fixtures_root / "dirty-worktree.manifest.json"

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
                "ERROR: generated fixture does not match dirty-worktree.manifest.json",
                file=sys.stderr,
            )
            return 1

    if args.json:
        print(json.dumps(manifest_payload, indent=2, ensure_ascii=False))
    else:
        print(
            f"Generated deterministic fixture 'dirty-worktree' at {args.output} "
            f"(HEAD={manifest_payload['head']})"
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
