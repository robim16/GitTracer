---

description: "Actionable, dependency-ordered task list for SPEC-008 Desktop Shell & Evolution Timeline"
---

# Tasks: Desktop Shell & Evolution Timeline (`SPEC-008`)

**Input**: Design documents from `/specs/008-desktop-shell-evolution-timeline/`
**Prerequisites**: [plan.md](file:///C:/Users/andre/OneDrive/Desktop/GitTracer/specs/008-desktop-shell-evolution-timeline/plan.md), [spec.md](file:///C:/Users/andre/OneDrive/Desktop/GitTracer/specs/008-desktop-shell-evolution-timeline/spec.md), [research.md](file:///C:/Users/andre/OneDrive/Desktop/GitTracer/specs/008-desktop-shell-evolution-timeline/research.md), [data-model.md](file:///C:/Users/andre/OneDrive/Desktop/GitTracer/specs/008-desktop-shell-evolution-timeline/data-model.md), [ipc-commands.md](file:///C:/Users/andre/OneDrive/Desktop/GitTracer/specs/008-desktop-shell-evolution-timeline/contracts/ipc-commands.md), [quickstart.md](file:///C:/Users/andre/OneDrive/Desktop/GitTracer/specs/008-desktop-shell-evolution-timeline/quickstart.md)

**Tests**: Required by Constitution VII (`gittracer-tests`) and `spec.md` (`SC-001`–`SC-007`).

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependencies on incomplete tasks)
- **[Story]**: Maps to user story from `spec.md` (`US1`, `US2`, `US3`, `US4`)
- Exact repository-relative paths included in every task

---

## Phase 1: Setup (Workspace & Scaffolding)

**Purpose**: Initialize `crates/gittracer-tauri` and `apps/desktop` aligned with the monorepo architecture.

- [ ] T001 Add `crates/gittracer-tauri` to workspace members in `Cargo.toml` and create `crates/gittracer-tauri/Cargo.toml`, `crates/gittracer-tauri/build.rs`, `crates/gittracer-tauri/tauri.conf.json` (with `frontendDist: "../../apps/desktop/dist"`, `devUrl: "http://localhost:1420"`, version `0.1.0`, `bundle.targets: ["nsis"]`), `crates/gittracer-tauri/capabilities/default.json`, and placeholder icons in `crates/gittracer-tauri/icons/`.
- [ ] T002 [P] Initialize `apps/desktop` Svelte 5 + Vite + Tailwind CSS + TypeScript (`strict: true`) project with `apps/desktop/package.json`, `apps/desktop/tsconfig.json`, `apps/desktop/svelte.config.js`, `apps/desktop/vite.config.ts`, `apps/desktop/index.html`, and `vitest` test script.
- [ ] T003 [P] Configure dark theme design tokens and explicit WCAG AA (≥ 4.5:1) semantic color utilities in `apps/desktop/src/app.css` and mount entrypoint in `apps/desktop/src/main.ts`.

**Checkpoint**: Both `crates/gittracer-tauri` and `apps/desktop` skeletons exist with matching version `0.1.0`.

---

## Phase 2: Foundational (Read-Only Core Additions, Pure IPC Shell & Shared Frontend Infrastructure)

**Purpose**: Blocking prerequisites required by all user stories (Constitution II & V).

### Core Additive Read-Only API (`gittracer-core`)

- [ ] T004 Add read-only structs (`IndexedFileSummary`, `CommitDiff`, `DiffFileEntry`, `DiffHunk`, `DiffLine`) in `crates/gittracer-core/src/model.rs` matching `data-model.md` (`IndexedFileSummary.file_id`, `IndexedFileSummary.current_path`, `IndexedFileSummary.is_deleted`, `IndexedFileSummary.last_commit_hash`; `CommitDiff.api_version`, `CommitDiff.repo_id`, `CommitDiff.commit_hash`, `CommitDiff.parent_hash`, `CommitDiff.is_merge`, `CommitDiff.total_additions`, `CommitDiff.total_deletions`, `CommitDiff.total_lines`, `CommitDiff.total_bytes`, `CommitDiff.files`; `DiffFileEntry.old_path`, `DiffFileEntry.new_path`, `DiffFileEntry.change_type`, `DiffFileEntry.additions`, `DiffFileEntry.deletions`, `DiffFileEntry.is_binary`, `DiffFileEntry.hunks`).
- [ ] T005 Add read-only SQLite helper `query_indexed_files` in `crates/gittracer-core/src/db/queries.rs`.
- [ ] T006 Implement `list_indexed_files(repo_path)` and `commit_diff(repo_path, commit_hash)` (via `git2` + `Diff::find_similar` with `DEFAULT_RENAME_THRESHOLD`, zero shell-out, zero `panic`) in `crates/gittracer-core/src/query.rs` and re-export them from `crates/gittracer-core/src/lib.rs`.
- [ ] T007 [P] Add integration tests for `list_indexed_files` and `commit_diff` (including rename detection on `with-renames`, root commit on `simple-linear`, and multi-module commits on `multi-module`) in `crates/gittracer-core/tests/diff_and_files_integration.rs`.

### Pure Tauri IPC Shell (`crates/gittracer-tauri`)

- [ ] T008 Implement all 14 pure IPC commands (`app_info`, `open_repo`, `repo_status`, `index_status`, `start_reindex`, `get_index_job`, `remove_repo_index`, `list_indexed_files`, `file_history`, `commit_summary`, `commit_diff`, `list_modules`, `module_evolution`, `ownership_stats`) returning `Result<T, ErrorEnvelope>` via `spawn_blocking` (no `unwrap`/`expect`/`panic`, `#![forbid(unsafe_code)]`) in `crates/gittracer-tauri/src/commands.rs` per `contracts/ipc-commands.md`.
- [ ] T009 Wire Tauri builder, `tauri-plugin-dialog`, and `invoke_handler` in `crates/gittracer-tauri/src/lib.rs` and `crates/gittracer-tauri/src/main.rs`, plus unit tests verifying JSON serialization of `ErrorEnvelope` (`RepoNotFound`, `BareRepositoryUnsupported`, `NotIndexed`, `GitError`) without `panic` in `crates/gittracer-tauri/src/commands.rs`.

### Frontend Shared Types, i18n, IPC Client & Preferences (`apps/desktop`)

- [ ] T010 [P] Mirror Rust JSON contracts (`ErrorEnvelope`, `RepoHandle`, `RepoStatus`, `IndexStatus`, `IndexJobInfo`, `IndexedFileSummary`, `FileHistoryResult`, `CommitSummary`, `CommitDiff`, `ModuleSummary`, `ModuleEvolution`, `OwnershipSummary`) in `apps/desktop/src/lib/types/ipc.ts`.
- [ ] T011 [P] Create single-source-of-truth Spanish dictionary in `apps/desktop/src/lib/i18n/es.ts` and typed helpers `t(key, params?)` and `translateError(envelope)` (mapping all `CoreError` codes to `UiErrorState` per `data-model.md`) in `apps/desktop/src/lib/i18n/index.ts`.
- [ ] T012 [P] Implement typed Tauri IPC client wrappers (no silent `catch`, forwarding `ErrorEnvelope` intact) in `apps/desktop/src/lib/services/tauriClient.ts`.
- [ ] T013 [P] Implement `localStorage` preferences service (`gittracer.desktop.prefs.v1`) matching `data-model.md` (`DesktopPreferences.version`, `DesktopPreferences.recentRepos`, `DesktopPreferences.diffViewMode`, `DesktopPreferences.followRenames`; `RecentRepositoryEntry.rootPath`, `RecentRepositoryEntry.displayName`, `RecentRepositoryEntry.repoId`, `RecentRepositoryEntry.lastOpenedUtc`) in `apps/desktop/src/lib/services/preferences.ts`.
- [ ] T014 Create reactive Svelte 5 session store matching `data-model.md` (`ActiveRepoSession.sessionToken`, `ActiveRepoSession.repoPath`, `ActiveRepoSession.repoHandle`, `ActiveRepoSession.repoStatus`, `ActiveRepoSession.indexStatus`, `ActiveRepoSession.activeJob`, `ActiveRepoSession.selectionMode`, `ActiveRepoSession.selectedFilePath`, `ActiveRepoSession.selectedModuleName`, `ActiveRepoSession.selectedCommitHash`, `ActiveRepoSession.followRenames`, `ActiveRepoSession.diffViewMode`, `ActiveRepoSession.diffExpandedFull`, `ActiveRepoSession.uiError`) with hot-switch polling cancellation and stale response discarding in `apps/desktop/src/lib/stores/repoSession.svelte.ts`.

**Checkpoint**: `cargo test -p gittracer-core -p gittracer-tauri` passes; Core, IPC, i18n, and `repoSession` foundations are ready.

---

## Phase 3: User Story 1 - Apertura de repositorio, estado del índice y repositorios recientes (Priority: P1) 🎯 MVP

**Goal**: Open local repos (picker or recents), display index status (`NotIndexed`, `Indexed`, `Indexing`, `Stale`), run non-blocking background indexing (`IndexProgress`), show non-modal `StaleIndexBanner`, and confirm removal (`remove_repo_index`).

**Independent Test**: Open unindexed, indexed, and `stale` fixture repos; trigger indexing without UI freeze; hot-switch repos during active job; confirm `remove_repo_index` dialog; verify localized `RepoNotFound` / `BareRepositoryUnsupported` errors.

- [ ] T015 [P] [US1] Write unit tests for `preferences` (dedupe, cap 20, remove) in `apps/desktop/src/__tests__/preferences.test.ts` and hot-switch `sessionToken` / job polling cleanup in `apps/desktop/src/__tests__/repoSession.test.ts`.
- [ ] T016 [P] [US1] Build `apps/desktop/src/lib/components/IndexProgress.svelte` displaying non-blocking background progress (`processed_commits`, `status`, error recovery button) using `i18n` and explicit WCAG AA classes.
- [ ] T017 [P] [US1] Build `apps/desktop/src/lib/components/StaleIndexBanner.svelte` as a non-modal high-contrast banner showing localized `StaleReason` and **"Reindexar"** CTA (choosing incremental or full mode per `StaleReason`).
- [ ] T018 [P] [US1] Build `apps/desktop/src/lib/components/ConfirmRemoveDialog.svelte` requiring explicit confirmation before calling `remove_repo_index` (clarifying that `.git` and working tree are untouched).
- [ ] T019 [US1] Build `apps/desktop/src/lib/components/RepoOpenBar.svelte` with folder picker dialog, recent repos list, index state chip (`NotIndexed` / `Indexed` / `Indexing` / `Stale`), explicit **"Indexar repositorio"** CTA when unindexed (no auto-index), and **"Remover de gitTracer"** trigger opening `ConfirmRemoveDialog`.

**Checkpoint**: User Story 1 delivers a standalone usable repo-opening & non-blocking indexing shell.

---

## Phase 4: User Story 2 - Navegación de evolución por archivo (siguiendo renames) y por módulo (Priority: P1)

**Goal**: Provide high-density `EvolutionTimeline` with equal-rank file mode (`follow_renames: true` default, `old_path → new_path` badges) and module mode (`list_modules`, `module_evolution`, `ownership_stats`), virtualized/paginated for long histories.

**Independent Test**: On `with-renames`, verify full rename lineage with badges and `follow_renames` toggle; on `multi-module`, verify module evolution and author ownership match `gittracer module`.

- [ ] T020 [US2] Build `apps/desktop/src/lib/components/EvolutionTimeline.svelte` supporting mode toggle (**Por archivo** / **Por módulo**), file picker backed by `list_indexed_files`, `follow_renames` toggle (default `true`), explicit `old_path → new_path` rename badges, module selector + compact `ownership_stats` summary, empty states, and progressive windowing/pagination for histories >200 entries.
- [ ] T021 [US2] Wire `file_history`, `list_indexed_files`, `list_modules`, `module_evolution`, and `ownership_stats` actions in `apps/desktop/src/lib/stores/repoSession.svelte.ts` with `sessionToken` guards to discard stale responses on rapid selection changes.

**Checkpoint**: User Story 2 enables full file-lineage and module-evolution browsing.

---

## Phase 5: User Story 3 - Inspección de diffs en `DiffPane` (unified / side-by-side y renames) (Priority: P2)

**Goal**: Display structured commit metadata (`commit_summary`) and diffs (`commit_diff`) in `unified` (default) or `side-by-side` mode with explicit rename highlights and truncation above 500 lines / 100 KB (**"Mostrar diff completo"**).

**Independent Test**: Open modification and rename commits on `with-renames`, toggle `unified` ↔ `side-by-side` (persisted), verify `old_path → new_path` badge, and verify truncation guard over threshold.

- [ ] T022 [P] [US3] Implement pure helpers (`DIFF_TRUNCATION_LINE_LIMIT = 500`, `DIFF_TRUNCATION_BYTE_LIMIT = 102_400`, `truncateCommitDiff`, `pairSideBySideLines`, `formatRenameLabel`) in `apps/desktop/src/lib/services/diffUtils.ts`.
- [ ] T023 [P] [US3] Write unit tests for truncation thresholds, side-by-side row pairing, and rename label formatting in `apps/desktop/src/__tests__/diffUtils.test.ts`.
- [ ] T024 [US3] Build `apps/desktop/src/lib/components/DiffPane.svelte` rendering commit header (`commit_summary`), `unified`/`side-by-side` toggle persisted in `DesktopPreferences.diffViewMode`, high-contrast diff lines, explicit rename header badge (`old_path → new_path`), and truncation banner with **"Mostrar diff completo"** button.

**Checkpoint**: User Story 3 completes visual diff inspection integrated with `EvolutionTimeline`.

---

## Phase 6: User Story 4 - Ergonomía de teclado, accesibilidad WCAG AA y localización en español (Priority: P2)

**Goal**: Deliver full keyboard navigation (`?`, `Esc`, `j`/`k`/↑/↓, `Tab`/`Shift+Tab`), shortcuts help overlay, 100% Spanish localization coverage, and verified WCAG AA contrast ratios.

**Independent Test**: Drive primary flows with keyboard only; run `i18n.test.ts`, `shortcuts.test.ts`, and `contrast.test.ts` verifying zero missing Spanish keys, input focus guard, and contrast ≥ 4.5:1.

- [ ] T025 [P] [US4] Implement keyboard shortcut dispatcher (`?` help, `Esc` close topmost overlay, `j`/`k`/↑/↓ timeline navigation, ignoring single-key shortcuts inside `input`/`textarea`/`select`) in `apps/desktop/src/lib/services/shortcuts.ts`.
- [ ] T026 [P] [US4] Build `apps/desktop/src/lib/components/ShortcutsHelpModal.svelte` listing localized keyboard shortcuts with accessible focus handling and `Esc` dismissal.
- [ ] T027 [P] [US4] Write unit tests for Spanish error code coverage (`apps/desktop/src/__tests__/i18n.test.ts`), shortcut guards (`apps/desktop/src/__tests__/shortcuts.test.ts`), and WCAG AA ≥ 4.5:1 contrast token pairs (`apps/desktop/src/__tests__/contrast.test.ts`).
- [ ] T028 [US4] Assemble the full high-density dark shell wiring `RepoOpenBar`, `StaleIndexBanner`, `IndexProgress`, `EvolutionTimeline`, `DiffPane`, `ConfirmRemoveDialog`, `ShortcutsHelpModal`, contextual `UiErrorState` banner, and keyboard listener in `apps/desktop/src/App.svelte`.

**Checkpoint**: All 4 user stories are integrated, keyboard-navigable, localized in Spanish, and WCAG AA verified.

---

## Phase 7: Polish, Verification & Windows NSIS Packaging

**Purpose**: Final validation gates, documentation update, and mandatory Windows NSIS installer generation (`guardrails.md` §11).

- [ ] T029 Update `README.md` with desktop app stack (`crates/gittracer-tauri`, `apps/desktop`), setup/dev/build commands, test commands, and NSIS packaging instructions.
- [ ] T030 Run full Rust checks (`cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`) and fix any warnings or failures.
- [ ] T031 Run frontend verification (`npm run check`, `npm test`, `npm run build` inside `apps/desktop`) and confirm clean `apps/desktop/dist/` output.
- [ ] T032 Execute Tauri Windows NSIS installer build (`tauri build --bundles nsis`), verify `.exe` artifact under `target/release/bundle/nsis/` (name, path, version `0.1.0`, size), ensure no binaries are tracked in Git, and run smoke test per `quickstart.md` (if blocked by environment/toolchain, report exact blocker per `guardrails.md` §11).

---

## Dependencies & Execution Order

- **Phase 1 (Setup)**: T001–T003 → no dependencies (T002, T003 parallel).
- **Phase 2 (Foundational)**: T004 → T005/T006 → T008 → T009; T010–T013 parallel → T014. Blocks all user stories.
- **Phase 3 (US1 — P1 MVP)**: Depends on Phase 2. T015–T018 parallel → T019.
- **Phase 4 (US2 — P1)**: Depends on Phase 2. T020–T021 (can run alongside US1 UI components).
- **Phase 5 (US3 — P2)**: Depends on Phase 2. T022–T023 parallel → T024.
- **Phase 6 (US4 — P2)**: Depends on US1–US3 components for T028; T025–T027 parallel beforehand.
- **Phase 7 (Polish & NSIS)**: Depends on Phases 1–6 complete.

## Implementation Strategy

1. **MVP Slice (Phases 1–3)**: Complete workspace scaffolding, read-only Core additions, pure IPC shell, shared frontend services, and `Repo open` + `IndexProgress` + `StaleIndexBanner`.
2. **Core Knowledge UX (Phase 4–5)**: Add `EvolutionTimeline` (file with renames + module with ownership) and `DiffPane` (`unified` / `side-by-side` + truncation).
3. **Ergonomics & Gate (Phases 6–7)**: Finish keyboard shortcuts, WCAG AA/i18n tests, `App.svelte` assembly, README, full builds, and Windows **NSIS** installer verification.
