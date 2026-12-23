#!/usr/bin/env python3
"""Deterministic generator for the `with-renames` fixture repository (`SPEC-003`)."""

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


def generate_with_renames(target_dir: Path) -> dict[str, object]:
    """Create a deterministic `with-renames` repository at `target_dir`."""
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

    alpha_v1 = "\n".join(
        [
            "line 01: alpha lineage header",
            "line 02: tracking file identity across moves",
            "line 03: deterministic fixture content block",
            "line 04: preserving causal evolution history",
            "line 05: git2 similarity rename threshold 50",
            "line 06: stable file identifier verification",
            "line 07: local-first sqlite index persistence",
            "line 08: zero shell-out in core hot paths",
            "line 09: normalized posix repository paths",
            "line 10: end of initial alpha content",
            "",
        ]
    )
    alpha_v2 = alpha_v1 + "line 11: minor update before first rename\n"
    gamma_v1 = (
        alpha_v2.replace(
            "line 01: alpha lineage header",
            "line 01: gamma lineage header after move",
        )
        + "line 12: small edit during rename to pkg/core/gamma.txt\n"
    )
    gamma_v2 = gamma_v1 + "line 13: final modification on gamma\n"

    template_content = "\n".join(
        [
            "template line 01: shared configuration blueprint",
            "template line 02: copied files must keep distinct lineage",
            "template line 03: source remains untouched in repo",
            "template line 04: end of template blueprint",
            "",
        ]
    )

    # C1: add initial files (alpha, ephemeral, template)
    _write_lf(target_dir / "src/alpha.txt", alpha_v1)
    _write_lf(target_dir / "ephemeral/notes.txt", "ephemeral first life v1\n")
    _write_lf(target_dir / "orig/template.txt", template_content)
    _run_git(target_dir, ["add", "src/alpha.txt", "ephemeral/notes.txt", "orig/template.txt"])
    c1 = _commit_staged(
        target_dir,
        "chore: add initial files for rename lineage fixture",
        "2026-03-01T10:00:00Z",
    )
    recorded.append(c1)

    # C2: modify src/alpha.txt
    _write_lf(target_dir / "src/alpha.txt", alpha_v2)
    _run_git(target_dir, ["add", "src/alpha.txt"])
    c2 = _commit_staged(
        target_dir,
        "feat: extend alpha before renaming",
        "2026-03-02T10:00:00Z",
    )
    recorded.append(c2)

    # C3: pure rename + directory move: src/alpha.txt -> lib/beta.txt
    (target_dir / "lib").mkdir(parents=True, exist_ok=True)
    _run_git(target_dir, ["mv", "src/alpha.txt", "lib/beta.txt"])
    c3 = _commit_staged(
        target_dir,
        "refactor: move src/alpha.txt to lib/beta.txt",
        "2026-03-03T10:00:00Z",
    )
    recorded.append(c3)

    # C4: rename + minor edit (>50% similarity): lib/beta.txt -> pkg/core/gamma.txt
    (target_dir / "pkg/core").mkdir(parents=True, exist_ok=True)
    _run_git(target_dir, ["mv", "lib/beta.txt", "pkg/core/gamma.txt"])
    _write_lf(target_dir / "pkg/core/gamma.txt", gamma_v1)
    _run_git(target_dir, ["add", "pkg/core/gamma.txt"])
    c4 = _commit_staged(
        target_dir,
        "refactor: rename lib/beta.txt to pkg/core/gamma.txt with edits",
        "2026-03-04T10:00:00Z",
    )
    recorded.append(c4)

    # C5: modify pkg/core/gamma.txt
    _write_lf(target_dir / "pkg/core/gamma.txt", gamma_v2)
    _run_git(target_dir, ["add", "pkg/core/gamma.txt"])
    c5 = _commit_staged(
        target_dir,
        "feat: append final line to gamma",
        "2026-03-05T10:00:00Z",
    )
    recorded.append(c5)

    # C6: delete ephemeral/notes.txt
    _run_git(target_dir, ["rm", "ephemeral/notes.txt"])
    c6 = _commit_staged(
        target_dir,
        "chore: remove ephemeral notes",
        "2026-03-06T10:00:00Z",
    )
    recorded.append(c6)

    # C7: recreate ephemeral/notes.txt at same path (must get a NEW file_id)
    _write_lf(
        target_dir / "ephemeral/notes.txt",
        "ephemeral second life completely recreated\n",
    )
    _run_git(target_dir, ["add", "ephemeral/notes.txt"])
    c7 = _commit_staged(
        target_dir,
        "feat: recreate ephemeral notes with new lineage",
        "2026-03-07T10:00:00Z",
    )
    recorded.append(c7)

    # C8: copy orig/template.txt -> copy/template_copy.txt (must NOT be detected as rename)
    _write_lf(target_dir / "copy/template_copy.txt", template_content)
    _run_git(target_dir, ["add", "copy/template_copy.txt"])
    c8 = _commit_staged(
        target_dir,
        "chore: copy template without removing original",
        "2026-03-08T10:00:00Z",
    )
    recorded.append(c8)

    return {
        "fixture": "with-renames",
        "branch": DEFAULT_BRANCH,
        "author_name": AUTHOR_NAME,
        "author_email": AUTHOR_EMAIL,
        "rename_chain": {
            "paths": ["src/alpha.txt", "lib/beta.txt", "pkg/core/gamma.txt"],
            "expected_commit_hashes": [
                c5["hash"],
                c4["hash"],
                c3["hash"],
                c2["hash"],
                c1["hash"],
            ],
            "rename_commits": [
                {
                    "commit_hash": c3["hash"],
                    "old_path": "src/alpha.txt",
                    "new_path": "lib/beta.txt",
                },
                {
                    "commit_hash": c4["hash"],
                    "old_path": "lib/beta.txt",
                    "new_path": "pkg/core/gamma.txt",
                },
            ],
        },
        "delete_recreate": {
            "path": "ephemeral/notes.txt",
            "first_add_commit": c1["hash"],
            "delete_commit": c6["hash"],
            "recreate_commit": c7["hash"],
        },
        "copy_case": {
            "original_path": "orig/template.txt",
            "copy_path": "copy/template_copy.txt",
            "copy_commit": c8["hash"],
        },
        "tracked_files": [
            "copy/template_copy.txt",
            "ephemeral/notes.txt",
            "orig/template.txt",
            "pkg/core/gamma.txt",
        ],
        "commits": recorded,
        "head": recorded[-1]["hash"],
    }


def main(argv: list[str] | None = None) -> int:
    fixtures_root = Path(__file__).resolve().parent
    parser = argparse.ArgumentParser(
        description="Generate deterministic `with-renames` fixture repository."
    )
    parser.add_argument(
        "--output",
        type=Path,
        default=fixtures_root / "with-renames",
        help="Target directory for the materialized fixture repository.",
    )
    parser.add_argument(
        "--write-manifest",
        action="store_true",
        help="Write the generated manifest to with-renames.manifest.json.",
    )
    parser.add_argument(
        "--verify",
        action="store_true",
        help="Verify generated commit hashes against with-renames.manifest.json.",
    )
    parser.add_argument(
        "--json",
        action="store_true",
        help="Print resulting commit manifest JSON to stdout.",
    )
    args = parser.parse_args(argv)

    manifest_payload = generate_with_renames(args.output.resolve())
    manifest_path = fixtures_root / "with-renames.manifest.json"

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
                "ERROR: generated fixture does not match with-renames.manifest.json",
                file=sys.stderr,
            )
            return 1

    if args.json:
        print(json.dumps(manifest_payload, indent=2, ensure_ascii=False))
    else:
        print(
            f"Generated deterministic fixture 'with-renames' at {args.output} "
            f"(HEAD={manifest_payload['head']})"
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
