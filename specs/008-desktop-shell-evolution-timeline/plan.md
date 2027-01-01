# Implementation Plan: Desktop Shell & Evolution Timeline (`SPEC-008`)

**Branch**: `feature/008-desktop-shell-evolution-timeline` | **Date**: 2027-01-01 | **Spec**: [spec.md](file:///C:/Users/andre/OneDrive/Desktop/GitTracer/specs/008-desktop-shell-evolution-timeline/spec.md)
**Input**: Feature specification from `/specs/008-desktop-shell-evolution-timeline/spec.md`

---

## Summary

Build the minimal, high-density desktop shell for gitTracer (Etapa 5, part 1):
1. Extend `gittracer-core` with two strictly read-only, additive operations (`list_indexed_files` and `commit_diff` via `git2`, zero shell-out).
2. Add `crates/gittracer-tauri` as a pure Tauri 2 IPC transport layer mapping `gittracer-core` calls to typed JSON commands returning `Result<T, ErrorEnvelope>` with zero `panic`/`unwrap`/`expect`, executed off the main UI thread via `spawn_blocking`.
3. Create `apps/desktop` using **Svelte 5 + Tailwind CSS + TypeScript (`strict`)** with a typed Spanish i18n dictionary (`es.ts`, zero hardcoded UI strings), dark theme with WCAG AA (≥ 4.5:1) explicit color classes, `Repo open` + recent repos + non-blocking `IndexProgress` + non-modal `stale` banner, `EvolutionTimeline` (file mode following renames + module mode with ownership), `DiffPane` (`unified`/`side-by-side`, rename highlights, 500-line / 100 KB truncation with **"Mostrar diff completo"**), and keyboard shortcuts (`?`, `Esc`, `j`/`k`/arrows, `Tab`/`Shift+Tab`).
4. Verify with Rust/IPC unit & integration tests, frontend unit tests, production builds, smoke test, and Windows **NSIS** installer generation (`guardrails.md` §11).

---

## Technical Context

**Language/Version**: Rust `1.82+` (`rustc 1.100.1` local), TypeScript (`strict`), Svelte 5, Node `22.18.0`, `npm 10.9.3`
**Primary Dependencies**:
- Rust: `gittracer-core` (`git2`, `rusqlite`, `serde`, `serde_json`, `thiserror`), `tauri` v2, `tauri-plugin-dialog` v2
- Frontend: `svelte` v5, `vite`, `tailwindcss`, `@tauri-apps/api` v2, `@tauri-apps/plugin-dialog` v2, `vitest`, `svelte-check`
**Storage**: Existing local SQLite index (`CURRENT_SCHEMA_VERSION` = 6, unchanged) + `localStorage` for `DesktopPreferences` (recent repos list, `diffViewMode`, `followRenames`)
**Testing**: `cargo test --workspace` (real `fixtures/repos/*` with `git2` & SQLite), `vitest` (frontend unit tests), `svelte-check`, production build + NSIS bundle verification
**Target Platform**: Windows desktop (Tauri 2 + WebView2, NSIS `.exe` installer)
**Project Type**: Desktop app (Tauri 2 Rust IPC shell + Svelte 5 frontend + additive read-only Core API)
**Performance Goals**: Zero UI thread blocking during background indexing; <200 ms perceived keyboard navigation across `EvolutionTimeline` and `DiffPane`; virtualized/paginated timeline for long histories; diff truncation at 500 lines / 100 KB
**Constraints**: Unidirectional architecture (no Git/SQLite in Tauri or frontend), zero `panic` across IPC, 100% Spanish UI localization without hardcoding, dark theme WCAG AA ≥ 4.5:1, zero repo mutations in `SPEC-008`, no Electron, NSIS bundle required
**Scale/Scope**: 1 new Rust crate (`crates/gittracer-tauri`), 1 new frontend app (`apps/desktop`), 2 additive read-only Core functions (`list_indexed_files`, `commit_diff`), 14 IPC commands, 0 new SQLite tables

---

## Constitution Check

*GATE: Passed before Phase 0 research and re-verified after Phase 1 design.*

- [x] **I. Identidad Causal**: Centers on file evolution (rename lineage) and module evolution/ownership; excludes generic Git client workflows (`branch`/`stash`/`remote`).
- [x] **II. Arquitectura Unidireccional y Local-First**: `crates/gittracer-tauri` is pure IPC transport; `list_indexed_files` and `commit_diff` live inside `gittracer-core` (`git2` + SQLite); no Electron; no shell-out to `git`.
- [x] **III. Knowledge Layer Causal**: Consumes `file_history(follow_renames: true)` and `module_evolution`/`ownership_stats`; surfaces `stale` non-modally without hiding or inventing history.
- [x] **IV. Mutaciones Seguras**: `SPEC-008` is strictly read-only inspection (plus indexing and confirmed `remove_repo_index`); `ChatPanel` and `ConfirmApplyDialog` (`preview`/`apply`) remain in `SPEC-009`.
- [x] **V. Interfaces Consistentes y UX de Alta Densidad**: Typed `ErrorEnvelope` IPC contract, Spanish i18n without hardcoding, dark theme WCAG AA ≥ 4.5:1, keyboard shortcuts (`?`, `Esc`, `j`/`k`/arrows, `Tab`/`Shift+Tab`), non-blocking `IndexProgress`, non-modal `stale` banner.
- [x] **VI. Privacidad y Secretos**: Local-only data; no network calls or API keys; `remove_repo_index` cleans local index on confirmed removal.
- [x] **VII. Testing Determinista**: Core/IPC tests run against real `fixtures/repos/*`; frontend tests cover i18n mapping, truncation, hot-switch token logic, shortcuts, and contrast ratios.
- [x] **Empaquetado NSIS (`guardrails.md` §11)**: Configured in `tauri.conf.json` and included in validation/build gate (binaries excluded from Git via `.gitignore`).

---

## Project Structure

### Documentation (this feature)

```text
specs/008-desktop-shell-evolution-timeline/
├── spec.md
├── checklists/
│   └── requirements.md
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
└── contracts/
    └── ipc-commands.md
```

### Source Code (repository root)

```text
Cargo.toml                                      # Add "crates/gittracer-tauri" to workspace members
crates/
├── gittracer-core/
│   └── src/
│       ├── lib.rs                              # Re-export list_indexed_files, commit_diff, new structs
│       ├── model.rs                            # IndexedFileSummary, CommitDiff, DiffFileEntry, DiffHunk, DiffLine
│       ├── query.rs                            # list_indexed_files() & commit_diff() via SQLite / git2
│       └── db/queries.rs                       # Read-only query_indexed_files() helper
│   └── tests/
│       └── diff_and_files_integration.rs       # Integration tests against real fixtures
├── gittracer-tauri/
│   ├── Cargo.toml
│   ├── build.rs
│   ├── tauri.conf.json                         # NSIS bundle config, frontendDist: ../../apps/desktop/dist
│   ├── capabilities/
│   │   └── default.json                        # Minimal core + dialog permissions
│   ├── icons/                                  # App icons for Tauri/NSIS
│   └── src/
│       ├── main.rs                             # Tauri entry point
│       ├── lib.rs                              # Builder + invoke_handler registration
│       └── commands.rs                         # Pure IPC wrappers returning Result<T, ErrorEnvelope>
apps/
└── desktop/
    ├── package.json
    ├── vite.config.ts
    ├── svelte.config.js
    ├── tsconfig.json                           # strict: true
    ├── index.html
    └── src/
        ├── app.css                             # Tailwind + dark theme WCAG AA tokens
        ├── main.ts                             # Mount Svelte 5 root
        ├── App.svelte                          # Minimal shell wiring layout + overlays
        └── lib/
            ├── types/ipc.ts                    # Mirror types of Rust JSON contracts
            ├── i18n/
            │   ├── es.ts                       # Single source of truth for all Spanish UI text & error codes
            │   └── index.ts                    # Typed t() & translateError(envelope)
            ├── services/
            │   ├── tauriClient.ts              # Typed invoke wrappers (no silent catch)
            │   ├── preferences.ts              # localStorage recent repos + UI prefs
            │   ├── diffUtils.ts                # Truncation (500 lines / 100 KB), side-by-side row pairing, rename label
            │   └── shortcuts.ts                # Keyboard handler (?, Esc, j/k, arrows, Tab)
            ├── stores/
            │   └── repoSession.svelte.ts       # ActiveRepoSession (Svelte 5 runes, sessionToken, polling)
            └── components/
                ├── RepoOpenBar.svelte          # Folder picker, recents drawer/list, remove confirmation, index state chip
                ├── IndexProgress.svelte        # Non-blocking background job progress bar
                ├── StaleIndexBanner.svelte     # Non-modal banner with reason + Reindexar action
                ├── EvolutionTimeline.svelte    # File (follow_renames) & module toggle, virtualized/paginated commit list, ownership summary
                ├── DiffPane.svelte             # unified / side-by-side viewer, rename badge, truncation banner
                ├── ConfirmRemoveDialog.svelte  # Explicit confirmation before remove_repo_index
                └── ShortcutsHelpModal.svelte   # ? overlay listing localized shortcuts
    └── src/__tests__/
        ├── i18n.test.ts
        ├── diffUtils.test.ts
        ├── preferences.test.ts
        ├── shortcuts.test.ts
        ├── repoSession.test.ts
        └── contrast.test.ts
```

**Structure Decision**: Matches the monorepo architecture in `plan/development-plan.md` and `gittracer-architecture/SKILL.md` (`crates/gittracer-tauri/` + `apps/desktop/`), keeping Rust IPC pure and Svelte 5 components focused strictly on rendering and user events.

---

## Complexity Tracking

No Constitution violations require exceptions. The only additive Core change is two read-only functions (`list_indexed_files`, `commit_diff`) required to keep Git/SQLite access strictly inside `gittracer-core`.
