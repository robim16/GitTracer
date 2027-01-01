# Quickstart & Validation Guide: Desktop Shell & Evolution Timeline (`SPEC-008`)

**Feature**: `008-desktop-shell-evolution-timeline`
**Prerequisites**:
- Rust `1.82+` (`cargo`, `clippy`, `rustfmt`)
- Node.js `22+` and `npm`
- Fixture repositories generated under `fixtures/repos/` (`simple-linear`, `with-renames`, `multi-module`)
- Windows WebView2 Runtime (for Tauri runtime smoke test) and NSIS toolchain (for `.exe` installer bundle)

---

## 1. Core & Tauri Workspace Checks

```powershell
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

**Expected**: All tests pass, including new read-only `commit_diff` / `list_indexed_files` integration tests against real `fixtures/repos/` (`with-renames`, `multi-module`, `simple-linear`) and `ErrorEnvelope` IPC tests in `crates/gittracer-tauri`.

---

## 2. Frontend Checks & Production Build

```powershell
cd apps/desktop
npm install
npm run check
npm test
npm run build
```

**Expected**: Zero TypeScript/Svelte errors, all unit tests passing (i18n error mapping, rename badge formatting, diff truncation threshold, hot repo switch store token, keyboard shortcuts, WCAG AA contrast matrix), and `apps/desktop/dist/` generated cleanly.

---

## 3. Tauri Desktop Smoke Test & NSIS Installer Build

```powershell
# From repository root (or apps/desktop using npx tauri)
npx --prefix apps/desktop tauri build --bundles nsis
```

**Expected**:
- NSIS installer `.exe` generated under `target/release/bundle/nsis/` (not tracked in Git).
- Report exact filename, path, version (`0.1.0`), and byte size.

---

## 4. End-to-End Manual Validation Scenarios

1. **Unindexed repo (`Repo open`)**: Open `fixtures/repos/with-renames` → verify empty state + **"Indexar repositorio"** button (no auto-index on open).
2. **Non-blocking indexing (`IndexProgress`)**: Click **"Indexar repositorio"** → verify progress updates and UI stays responsive.
3. **File evolution with renames (`EvolutionTimeline`)**: Select the renamed file → verify `follow_renames` active by default and `old_path → new_path` badge visible on rename commits. Toggle off and verify only exact-path commits remain.
4. **Module evolution & ownership**: Open `fixtures/repos/multi-module` (indexed) → switch to **Por módulo** → select a module → verify commits and ownership summary match `gittracer module`.
5. **Diff viewer (`DiffPane`)**: Inspect a rename commit in `unified` mode → toggle to `side-by-side` → confirm highlight of `old_path → new_path` and persistence across commits.
6. **Keyboard ergonomics**: Press `?` (help overlay opens) → `Esc` (closes) → `j`/`k` and `↑`/`↓` (timeline navigates and updates `DiffPane`).
7. **Stale banner**: Advance `HEAD` externally in a temp copy → reopen → verify non-modal `stale` banner with **"Reindexar"** action.
8. **Remove repo**: Choose **"Remover de gitTracer"** on a test entry → confirm modal → verify entry removed and local index cleaned without altering `.git`.
9. **Error localization**: Attempt to open a non-Git folder → verify localized Spanish error message for `RepoNotFound` without crash.
