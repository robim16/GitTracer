# Phase 0 Research: Desktop Shell & Evolution Timeline (`SPEC-008`)

**Feature**: `008-desktop-shell-evolution-timeline`
**Date**: 2027-01-01
**Purpose**: Resolve technical decisions for `crates/gittracer-tauri`, `apps/desktop`, and read-only Core additions before creating `tasks.md`.

---

## Decision 1: Tauri 2 Shell Location & Workspace Integration

- **Decision**: Add `crates/gittracer-tauri` as a member of the root Cargo workspace (`Cargo.toml`), pointing `frontendDist` to `../../apps/desktop/dist` and `devUrl` to `http://localhost:1420`. Keep `apps/desktop` as an independent Vite + Svelte 5 + Tailwind CSS + TypeScript (`strict`) package.
- **Rationale**: Matches the target monorepo layout in `plan/development-plan.md` and `gittracer-architecture/SKILL.md`, keeps `gittracer-core` decoupled from Tauri, and reuses the workspace `git2`/`rusqlite`/`serde` dependencies cleanly without duplicating lockfiles.
- **Alternatives considered**:
  - Placing `src-tauri/` inside `apps/desktop/`: rejected because it diverges from the monorepo convention (`crates/gittracer-tauri/`).
  - Migrating to Electron: strictly prohibited by Constitution II & VII and `guardrails.md` §7.

## Decision 2: Frontend Package Manager & Build Toolchain

- **Decision**: Use **`npm`** (`v10.9.3` installed alongside Node `v22.18.0`) in `apps/desktop` with a committed `package-lock.json` and scripts for `dev`, `build`, `check` (`svelte-check`), `test` (`vitest`), and `tauri` CLI.
- **Rationale**: Both `npm` and `pnpm` are installed locally, and `npm` is universally pre-bundled with Node.js on developer machines and CI without requiring extra Corepack setup.
- **Alternatives considered**:
  - `pnpm`: viable, slightly faster disk cache, but adds an extra prerequisite vs stock `npm`.

## Decision 3: Structured Diff Retrieval (`commit_diff`) & File Picker (`list_indexed_files`)

- **Decision**: Add two strictly **read-only**, additive functions to `gittracer-core`:
  1. `commit_diff(repo_path: &Path, commit_hash: &str) -> Result<CommitDiff, CoreError>`: computes the diff of a commit against its first parent (or empty tree for root commits) using `git2` (`DiffOptions` + `Diff::find_similar` with `DEFAULT_RENAME_THRESHOLD`) returning structured `FileDiffDetail` entries (`old_path`, `new_path`, `change_type`, `additions`, `deletions`, `is_binary`, `hunks`, `total_lines`, `byte_size`).
  2. `list_indexed_files(repo_path: &Path) -> Result<Vec<IndexedFileSummary>, CoreError>`: reads `files` from local SQLite ordered deterministically so `apps/desktop` populates the file selector in `EvolutionTimeline` without scanning `.git` or the filesystem.
- **Rationale**: Enforces Constitution II (unidirectional architecture — UI and Tauri never invoke `git`, never open `.git`, never touch SQLite). Note that `commit_summary` currently returns metadata + file change stats without hunk lines, so `commit_diff` is the minimum read-only contract needed by `DiffPane`.
- **Alternatives considered**:
  - Computing diffs in `crates/gittracer-tauri`: rejected because it violates the rule that `crates/gittracer-tauri` is pure IPC transport with zero Git logic.
  - Parsing `git show` stdout in Rust or JS: strictly prohibited (`guardrails.md` §7).

## Decision 4: IPC Error Contract & Non-Blocking Progress Monitoring

- **Decision**: Every Tauri command returns `Result<T, ErrorEnvelope>` (never panicking, `unwrap`/`expect`/`panic` denied via crate attributes matching `gittracer-core`). Background indexing progress is monitored via a Tauri-side polling subscription (`get_index_job`) driven by a controlled interval timer in `apps/desktop` (e.g. 250 ms while `status === 'running'`), cancelled immediately on hot repository switch without terminating the SQLite background job.
- **Rationale**: `gittracer-core::reindex` already runs in a background thread and persists progress in `index_jobs`. Using `get_index_job` polling keeps `crates/gittracer-tauri` minimal and stateless with zero risk of dropped event-bus messages or leaked background tasks when switching repos rapidly.
- **Alternatives considered**:
  - Dedicated Tauri event stream thread per repo: more moving parts and race conditions when hot-switching repos; polling `get_index_job` every 250 ms with an active `sessionToken` guarantees clean cancellation on switch.

## Decision 5: Virtualization & Diff Truncation in `apps/desktop`

- **Decision**: Implement lightweight windowing/pagination in `EvolutionTimeline` (initial render window of visible rows + overscan, or progressive chunk rendering for >200 entries) without heavy third-party grid libraries. In `DiffPane`, render a custom lightweight diff viewer supporting `unified` (default) and `side-by-side` modes with explicit rename headers (`old_path → new_path`), truncating display when `total_lines > 500` or `byte_size > 102_400` bytes with an explicit **"Mostrar diff completo"** toggle.
- **Rationale**: Matches Sublime Merge's speed and low overhead without pulling in Monaco Editor (heavy bundle + slow startup) for a read-only inspection view in `SPEC-008`.
- **Alternatives considered**:
  - Monaco Editor: adds several MB to the bundle and significant startup latency for simple read-only unified/side-by-side inspection; can be reconsidered later only if editing is needed.

## Decision 6: Spanish Localization (`i18n`) Without Hardcoded Strings

- **Decision**: Create a lightweight, strongly typed TypeScript dictionary module under `apps/desktop/src/lib/i18n/es.ts` + typed helper `t(key, params?)` and `translateError(envelope)` mapping every `ErrorEnvelope.error.code` to Spanish copy.
- **Rationale**: Zero external runtime overhead, compile-time TypeScript checking for every key referenced by components, and trivial automated testing that all `CoreError` codes and UI keys exist in `es.ts`.
- **Alternatives considered**:
  - `svelte-i18n` / `i18next`: unnecessary bundle and async loading complexity when the desktop app is local-first and single-locale (`es`) in the MVP.

## Decision 7: Dark Theme, Diff Contrast & WCAG AA Compliance

- **Decision**: Configure Tailwind CSS v4 (or v3.4) with semantic CSS custom properties for the dark theme (slate/zinc charcoal base `#0f1117` / `#161b22` inspired by Sublime Merge density). Enforce explicit foreground text classes on every button, badge, chip, and diff line (e.g., `bg-emerald-700 text-white`, `bg-amber-400 text-slate-950`, `bg-rose-700 text-white`, `bg-sky-700 text-white`), verified by a unit test or contrast check helper ensuring ratio ≥ 4.5:1 for all token pairs.
- **Rationale**: Directly fulfills Constitution V and the global WCAG AA accessibility rule.

## Decision 8: Local Persistence of Recent Repositories & UI Preferences

- **Decision**: Store recent repositories (`RecentRepositoryEntry[]`) and UI preferences (`diffViewMode: 'unified' | 'side-by-side'`) in browser `localStorage` under a versioned key (`gittracer.desktop.prefs.v1`) wrapped by a typed service (`src/lib/services/preferences.ts`). Never store credentials, API keys, `.git` contents, or index data in `localStorage`.
- **Rationale**: Zero backend schema change required, instantaneous startup, isolated cleanly behind a service so it can be swapped for Tauri store later if needed.

## Decision 9: Windows NSIS Packaging Verification

- **Decision**: Configure `crates/gittracer-tauri/tauri.conf.json` with `"bundle": { "active": true, "targets": ["nsis"] }` and aligned version `0.1.0` matching `Cargo.toml`. When running `tauri build --bundles nsis`, Tauri CLI handles NSIS bundling (`makensis` is not currently on global `PATH`; Tauri downloads/uses its cached NSIS toolset on Windows). If network/toolchain blocks downloading NSIS during implementation, report the exact blocker per `guardrails.md` §11.
- **Rationale**: Required closing gate for every desktop feature starting at Etapa 5 (`guardrails.md` §11).
