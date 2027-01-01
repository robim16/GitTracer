<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import ConfirmRemoveDialog from './lib/components/ConfirmRemoveDialog.svelte';
  import DiffPane from './lib/components/DiffPane.svelte';
  import EvolutionTimeline from './lib/components/EvolutionTimeline.svelte';
  import IndexProgress from './lib/components/IndexProgress.svelte';
  import RepoOpenBar from './lib/components/RepoOpenBar.svelte';
  import ShortcutsHelpModal from './lib/components/ShortcutsHelpModal.svelte';
  import StaleIndexBanner from './lib/components/StaleIndexBanner.svelte';
  import { es, formatMessage } from './lib/i18n';
  import { handleGlobalShortcut } from './lib/services/shortcuts';
  import { pickRepositoryFolder } from './lib/services/tauriClient';
  import { createReactiveRepoSession } from './lib/stores/repoSession.svelte';
  import { deriveTimelineItems } from './lib/stores/repoSessionController';
  import type { RecentRepositoryEntry } from './lib/types/ipc';

  const session = createReactiveRepoSession();
  const snap = $derived(session.value);
  const timelineItems = $derived(deriveTimelineItems(snap));

  let helpOpen = $state(false);
  let pendingRemove = $state<RecentRepositoryEntry | null>(null);

  async function handlePickFolder(): Promise<void> {
    try {
      const selected = await pickRepositoryFolder(es.repoBar.pickerTitle);
      if (selected) {
        await session.controller.openRepository(selected);
      }
    } catch (error) {
      session.controller.reportError(error);
    }
  }

  function handleErrorAction(): void {
    const err = snap.uiError;
    if (!err) return;
    switch (err.actionKind) {
      case 'choose_repo':
        void handlePickFolder();
        break;
      case 'remove_recent':
        if (snap.repoPath) {
          session.controller.removeRecentEntryOnly(snap.repoPath);
        }
        break;
      case 'start_index':
        void session.controller.startReindex('full');
        break;
      case 'start_full_reindex':
        void session.controller.startReindex('full');
        break;
      case 'retry':
        if (snap.repoPath) {
          void session.controller.openRepository(snap.repoPath);
        } else {
          session.controller.clearError();
        }
        break;
      default:
        session.controller.clearError();
    }
  }

  function onWindowKeydown(event: KeyboardEvent): void {
    const handled = handleGlobalShortcut(event, {
      onToggleHelp: () => {
        helpOpen = !helpOpen;
      },
      onEscape: () => {
        if (pendingRemove) {
          pendingRemove = null;
        } else if (helpOpen) {
          helpOpen = false;
        } else if (snap.uiError) {
          session.controller.clearError();
        }
      },
      onNextCommit: () => {
        void session.controller.navigateTimeline(1);
      },
      onPrevCommit: () => {
        void session.controller.navigateTimeline(-1);
      },
      onToggleDiffMode: () => {
        if (snap.commitDiff) {
          session.controller.toggleDiffViewMode();
        }
      },
    });
    if (handled) {
      event.preventDefault();
    }
  }

  onMount(() => {
    void session.controller.init();
    window.addEventListener('keydown', onWindowKeydown);
  });

  onDestroy(() => {
    window.removeEventListener('keydown', onWindowKeydown);
    session.destroy();
  });

  const isNotIndexed = $derived(
    snap.repoStatus !== null &&
      snap.indexStatus !== null &&
      !snap.indexStatus.db_exists &&
      snap.activeJob?.status !== 'running',
  );
</script>

<div class="flex h-full w-full flex-col overflow-hidden bg-[#0d1117] text-[#e6edf3]">
  <RepoOpenBar
    coreApiVersion={snap.coreApiVersion}
    repoPath={snap.repoPath}
    repoStatus={snap.repoStatus}
    indexStatus={snap.indexStatus}
    activeJob={snap.activeJob}
    recentRepos={snap.preferences.recentRepos}
    isLoadingRepo={snap.isLoadingRepo}
    onPickFolder={() => void handlePickFolder()}
    onOpenRecent={(path) => void session.controller.openRepository(path)}
    onRequestRemove={(entry) => (pendingRemove = entry)}
    onStartReindex={(mode) => void session.controller.startReindex(mode)}
    onToggleHelp={() => (helpOpen = !helpOpen)}
  />

  {#if snap.indexStatus?.is_stale}
    <StaleIndexBanner
      staleReason={snap.indexStatus.stale_reason}
      isIndexing={snap.activeJob?.status === 'running'}
      onReindex={(mode) => void session.controller.startReindex(mode)}
    />
  {/if}

  {#if snap.activeJob}
    <IndexProgress
      job={snap.activeJob}
      onRetry={() => void session.controller.startReindex(snap.activeJob?.mode ?? 'full')}
      onDismiss={() => session.controller.dismissFinishedJob()}
    />
  {/if}

  {#if snap.uiError}
    <div
      class="flex flex-wrap items-center justify-between gap-2 border-b border-[#b91c1c] bg-[#3b1214] px-3 py-2 text-xs text-[#fecaca]"
      role="alert"
    >
      <div class="flex flex-wrap items-center gap-2 min-w-0">
        <span class="shrink-0 rounded bg-[#b91c1c] px-1.5 py-0.5 font-semibold text-white">
          {snap.uiError.title}
        </span>
        <span class="text-[#fee2e2]">{snap.uiError.message}</span>
        {#if snap.uiError.technicalHint}
          <span class="font-mono-code text-[11px] text-[#fca5a5]">
            {snap.uiError.technicalHint}
          </span>
        {/if}
      </div>
      <div class="flex items-center gap-1.5 shrink-0">
        {#if snap.uiError.actionKind}
          <button
            type="button"
            class="rounded bg-[#b91c1c] px-2.5 py-1 font-semibold text-white hover:bg-[#dc2626]"
            onclick={handleErrorAction}
          >
            {es.errors.actionLabels[snap.uiError.actionKind]}
          </button>
        {/if}
        <button
          type="button"
          class="rounded border border-[#7f1d1d] bg-[#450a0a] px-2 py-1 font-medium text-[#fecaca] hover:bg-[#7f1d1d] hover:text-white"
          onclick={() => session.controller.clearError()}
        >
          {es.repoBar.closeError}
        </button>
      </div>
    </div>
  {/if}

  <main class="min-h-0 flex-1 overflow-hidden">
    {#if !snap.repoStatus}
      <div class="flex h-full flex-col items-center justify-center p-8 text-center">
        <div class="max-w-lg rounded-lg border border-[#30363d] bg-[#161b22] p-6">
          <h1 class="text-base font-semibold text-[#e6edf3]">{es.emptyState.noRepoTitle}</h1>
          <p class="mt-2 text-xs leading-relaxed text-[#b1bac4]">
            {es.emptyState.noRepoDescription}
          </p>
          <button
            type="button"
            class="mt-4 rounded bg-[#0369a1] px-4 py-2 text-xs font-semibold text-white hover:bg-[#0284c7]"
            onclick={() => void handlePickFolder()}
          >
            {es.repoBar.openFolder}
          </button>

          {#if snap.preferences.recentRepos.length > 0}
            <div class="mt-5 border-t border-[#30363d] pt-4 text-left">
              <div class="mb-2 text-[11px] font-semibold uppercase tracking-wide text-[#b1bac4]">
                {es.repoBar.recentsLabel}
              </div>
              <ul class="space-y-1.5">
                {#each snap.preferences.recentRepos.slice(0, 6) as entry (entry.rootPath)}
                  <li class="flex items-center justify-between gap-2 rounded border border-[#30363d] bg-[#0d1117] px-3 py-2">
                    <button
                      type="button"
                      class="min-w-0 flex-1 text-left"
                      onclick={() => void session.controller.openRepository(entry.rootPath)}
                    >
                      <div class="truncate text-xs font-semibold text-[#e6edf3]">{entry.displayName}</div>
                      <div class="truncate font-mono-code text-[10px] text-[#b1bac4]">{entry.rootPath}</div>
                    </button>
                    <button
                      type="button"
                      class="shrink-0 rounded bg-[#7f1d1d] px-2 py-0.5 text-[10px] font-semibold text-white hover:bg-[#991b1b]"
                      onclick={() => (pendingRemove = entry)}
                    >
                      {es.repoBar.removeRecent}
                    </button>
                  </li>
                {/each}
              </ul>
            </div>
          {/if}
        </div>
      </div>
    {:else if isNotIndexed}
      <div class="flex h-full flex-col items-center justify-center p-8 text-center">
        <div class="max-w-lg rounded-lg border border-[#30363d] bg-[#161b22] p-6">
          <h1 class="text-base font-semibold text-[#e6edf3]">{es.emptyState.notIndexedTitle}</h1>
          <p class="mt-2 text-xs leading-relaxed text-[#b1bac4]">
            {es.emptyState.notIndexedDescription}
          </p>
          <p class="mt-2 font-mono-code break-all rounded border border-[#30363d] bg-[#0d1117] px-2 py-1 text-[11px] text-[#b1bac4]">
            {formatMessage(es.emptyState.notIndexedHint, { path: snap.repoStatus.canonical_root })}
          </p>
          <button
            type="button"
            class="mt-4 rounded bg-[#047857] px-4 py-2 text-xs font-semibold text-white hover:bg-[#059669]"
            onclick={() => void session.controller.startReindex('full')}
          >
            {es.repoBar.indexNow}
          </button>
        </div>
      </div>
    {:else}
      <div class="grid h-full min-h-0 grid-cols-1 md:grid-cols-[320px_1fr] lg:grid-cols-[360px_1fr]">
        <EvolutionTimeline
          selectionMode={snap.selectionMode}
          indexedFiles={snap.indexedFiles}
          selectedFilePath={snap.selectedFilePath}
          followRenames={snap.followRenames}
          hasMultipleLineages={snap.fileHistory?.has_multiple_lineages_for_path ?? false}
          modules={snap.modules}
          selectedModuleName={snap.selectedModuleName}
          ownershipSummary={snap.ownershipSummary}
          items={timelineItems}
          selectedCommitHash={snap.selectedCommitHash}
          isLoading={snap.isLoadingTimeline}
          onChangeMode={(mode) => void session.controller.setSelectionMode(mode)}
          onSelectFile={(path) => void session.controller.selectFile(path)}
          onToggleFollowRenames={(enabled) => void session.controller.setFollowRenames(enabled)}
          onSelectModule={(name) => void session.controller.selectModule(name)}
          onSelectCommit={(hash) => void session.controller.selectCommit(hash)}
        />
        <DiffPane
          commitSummary={snap.commitSummary}
          commitDiff={snap.commitDiff}
          diffViewMode={snap.diffViewMode}
          expandedFull={snap.diffExpandedFull}
          isLoading={snap.isLoadingDiff}
          onSetViewMode={(mode) => session.controller.setDiffViewMode(mode)}
          onExpandFull={() => session.controller.expandFullDiff()}
        />
      </div>
    {/if}
  </main>

  {#if pendingRemove}
    <ConfirmRemoveDialog
      entry={pendingRemove}
      onCancel={() => (pendingRemove = null)}
      onConfirm={(rootPath) => {
        pendingRemove = null;
        void session.controller.removeRepository(rootPath);
      }}
    />
  {/if}

  {#if helpOpen}
    <ShortcutsHelpModal onClose={() => (helpOpen = false)} />
  {/if}
</div>
