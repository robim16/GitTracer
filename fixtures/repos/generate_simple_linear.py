#!/usr/bin/env python3
"""Deterministic generator for the `simple-linear` fixture repository."""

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

COMMITS = [
    {
        "message": "chore: initialize project notes",
        "timestamp_utc": "2026-01-01T10:00:00Z",
        "notes_content": "line 1: initialize causal memory\n",
    },
    {
        "message": "feat: add initial causal note",
        "timestamp_utc": "2026-01-02T10:00:00Z",
        "notes_content": (
            "line 1: initialize causal memory\n"
            "line 2: track linear evolution\n"
        ),
    },
    {
        "message": "docs: clarify linear milestone",
        "timestamp_utc": "2026-01-03T10:00:00Z",
        "notes_content": (
            "line 1: initialize causal memory\n"
            "line 2: track linear evolution\n"
            "line 3: milestone verified\n"
        ),
    },
]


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


def generate_simple_linear(target_dir: Path) -> list[dict[str, str]]:
    """Create a deterministic `simple-linear` repository at `target_dir`."""
    _clean_dir(target_dir)
    _run_git(target_dir, ["init"])
    _run_git(target_dir, ["symbolic-ref", "HEAD", f"refs/heads/{DEFAULT_BRANCH}"])
    _run_git(target_dir, ["config", "core.autocrlf", "false"])
    _run_git(target_dir, ["config", "core.eol", "lf"])
    _run_git(target_dir, ["config", "commit.gpgsign", "false"])
    _run_git(target_dir, ["config", "tag.gpgsign", "false"])
    _run_git(target_dir, ["config", "user.name", AUTHOR_NAME])
    _run_git(target_dir, ["config", "user.email", AUTHOR_EMAIL])

    notes_path = target_dir / "notes.txt"
    recorded: list[dict[str, str]] = []

    for spec in COMMITS:
        notes_path.write_bytes(spec["notes_content"].encode("utf-8"))
        _run_git(target_dir, ["add", "notes.txt"])
        commit_env = {
            "GIT_AUTHOR_NAME": AUTHOR_NAME,
            "GIT_AUTHOR_EMAIL": AUTHOR_EMAIL,
            "GIT_AUTHOR_DATE": spec["timestamp_utc"],
            "GIT_COMMITTER_NAME": AUTHOR_NAME,
            "GIT_COMMITTER_EMAIL": AUTHOR_EMAIL,
            "GIT_COMMITTER_DATE": spec["timestamp_utc"],
        }
        _run_git(
            target_dir,
            ["commit", "--no-gpg-sign", "-m", spec["message"]],
            env_overrides=commit_env,
        )
        commit_hash = _run_git(target_dir, ["rev-parse", "HEAD"])
        recorded.append(
            {
                "hash": commit_hash,
                "message": spec["message"],
                "timestamp_utc": spec["timestamp_utc"],
            }
        )

    return recorded


def main(argv: list[str] | None = None) -> int:
    fixtures_root = Path(__file__).resolve().parent
    parser = argparse.ArgumentParser(
        description="Generate deterministic `simple-linear` fixture repository."
    )
    parser.add_argument(
        "--output",
        type=Path,
        default=fixtures_root / "simple-linear",
        help="Target directory for the materialized fixture repository.",
    )
    parser.add_argument(
        "--verify",
        action="store_true",
        help="Verify generated commit hashes against simple-linear.manifest.json.",
    )
    parser.add_argument(
        "--json",
        action="store_true",
        help="Print resulting commit manifest JSON to stdout.",
    )
    args = parser.parse_args(argv)

    commits = generate_simple_linear(args.output.resolve())
    manifest_payload = {
        "fixture": "simple-linear",
        "branch": DEFAULT_BRANCH,
        "author_name": AUTHOR_NAME,
        "author_email": AUTHOR_EMAIL,
        "tracked_files": ["notes.txt"],
        "commits": commits,
        "head": commits[-1]["hash"],
    }

    if args.verify:
        manifest_path = fixtures_root / "simple-linear.manifest.json"
        expected = json.loads(manifest_path.read_text(encoding="utf-8"))
        if expected != manifest_payload:
            print(
                "ERROR: generated fixture does not match simple-linear.manifest.json",
                file=sys.stderr,
            )
            return 1

    if args.json:
        print(json.dumps(manifest_payload, indent=2, ensure_ascii=False))
    else:
        print(
            f"Generated deterministic fixture 'simple-linear' at {args.output} "
            f"(HEAD={commits[-1]['hash']})"
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
