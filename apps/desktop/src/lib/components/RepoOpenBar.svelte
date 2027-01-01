<script lang="ts">
  import { es, formatMessage } from '../i18n';
  import type {
    IndexJobInfo,
    IndexMode,
    IndexState,
    IndexStatus,
    RecentRepositoryEntry,
    RepoStatus,
  } from '../types/ipc';

  interface Props {
    coreApiVersion: string;
    repoPath: string | null;
    repoStatus: RepoStatus | null;
    indexStatus: IndexStatus | null;
    activeJob: IndexJobInfo | null;
    recentRepos: RecentRepositoryEntry[];
    isLoadingRepo: boolean;
    onPickFolder: () => void;
    onOpenRecent: (path: string) => void;
    onRequestRemove: (entry: RecentRepositoryEntry) => void;
    onStartReindex: (mode: IndexMode) => void;
    onToggleHelp: () => void;
  }

  let {
    coreApiVersion,
    repoPath,
    repoStatus,
    indexStatus,
    activeJob,
    recentRepos,
    isLoadingRepo,
    onPickFolder,
    onOpenRecent,
    onRequestRemove,
    onStartReindex,
    onToggleHelp,
  }: Props = $props();

  let recentsOpen = $state(false);

  const effectiveIndexState = $derived.by<IndexState | null>(() => {
    if (activeJob?.status === 'running') {
      return 'indexing';
    }
    if (indexStatus) {
      return indexStatus.index_state;
    }
    return repoStatus?.index_state ?? null;
  });

  const indexBadgeClass = $derived.by(() => {
    switch (effectiveIndexState) {
      case 'indexed':
        return 'bg-[#047857] text-white';
      case 'indexing':
        return 'bg-[#0369a1] text-white';
      case 'stale':
        return 'bg-[#f59e0b] text-slate-950';
      case 'behind':
        return 'bg-[#d97706] text-slate-950';
      default:
        return 'bg-[#334155] text-white';
    }
  });

  const dirtyCount = $derived(
    repoStatus
      ? repoStatus.worktree.staged + repoStatus.worktree.modified + repoStatus.worktree.untracked
      : 0,
  );

  const activeRecentEntry = $derived.by<RecentRepositoryEntry | null>(() => {
    if (!repoPath) return null;
    return (
      recentRepos.find(
        (r) => r.rootPath.replace(/\\/g, '/').toLowerCase() === repoPath.replace(/\\/g, '/').toLowerCase(),
      ) ?? {
        rootPath: repoPath,
        displayName: repoStatus?.name ?? repoPath,
        lastOpenedUtc: new Date().toISOString(),
      }
    );
  });

  const branchLabel = $derived.by(() => {
    if (!repoStatus) return null;
    if (repoStatus.is_unborn) return es.repoBar.branchUnborn;
    if (repoStatus.is_detached) return es.repoBar.branchDetached;
    return repoStatus.head_branch ?? es.repoBar.branchDetached;
  });
</script>

<header class="relative flex flex-wrap items-center gap-2 border-b border-[#30363d] bg-[#161b22] px-3 py-2">
  <div class="flex items-center gap-2 pr-2 border-r border-[#30363d]">
    <span class="rounded bg-[#0369a1] px-1.5 py-0.5 font-mono-code text-xs font-bold text-white">
      gT
    </span>
    <span class="text-sm font-semibold tracking-tight text-[#e6edf3]">{es.app.name}</span>
    <span class="hidden sm:inline font-mono-code text-[10px] text-[#b1bac4]">
      {formatMessage(es.app.versionLabel, { version: coreApiVersion })}
    </span>
  </div>

  <button
    type="button"
    disabled={isLoadingRepo}
    class="rounded bg-[#0369a1] px-2.5 py-1 text-xs font-semibold text-white hover:bg-[#0284c7] disabled:opacity-50"
    onclick={onPickFolder}
  >
    {es.repoBar.openFolder}
  </button>

  <div class="relative">
    <button
      type="button"
      class="rounded border border-[#30363d] bg-[#21262d] px-2.5 py-1 text-xs font-medium text-[#e6edf3] hover:bg-[#30363d]"
      onclick={() => (recentsOpen = !recentsOpen)}
      aria-expanded={recentsOpen}
    >
      {es.repoBar.recentsLabel} ({recentRepos.length})
    </button>

    {#if recentsOpen}
      <div
        class="absolute left-0 top-full z-40 mt-1 w-80 rounded-md border border-[#30363d] bg-[#161b22] p-1.5 shadow-2xl"
      >
        {#if recentRepos.length === 0}
          <p class="px-2 py-2 text-xs text-[#b1bac4]">{es.repoBar.noRecents}</p>
        {:else}
          <ul class="max-h-72 overflow-y-auto space-y-1">
            {#each recentRepos as entry (entry.rootPath)}
              <li class="flex items-center justify-between gap-2 rounded px-2 py-1.5 hover:bg-[#21262d]">
                <button
                  type="button"
                  class="min-w-0 flex-1 text-left"
                  onclick={() => {
                    recentsOpen = false;
                    onOpenRecent(entry.rootPath);
                  }}
                >
                  <div class="truncate text-xs font-semibold text-[#e6edf3]">{entry.displayName}</div>
                  <div class="truncate font-mono-code text-[10px] text-[#b1bac4]">{entry.rootPath}</div>
                </button>
                <button
                  type="button"
                  class="shrink-0 rounded bg-[#7f1d1d] px-1.5 py-0.5 text-[10px] font-semibold text-white hover:bg-[#991b1b]"
                  title={es.repoBar.removeFromApp}
                  onclick={() => {
                    recentsOpen = false;
                    onRequestRemove(entry);
                  }}
                >
                  ✕
                </button>
              </li>
            {/each}
          </ul>
        {/if}
      </div>
    {/if}
  </div>

  {#if repoStatus}
    <div class="flex min-w-0 items-center gap-2 pl-2 border-l border-[#30363d]">
      <span class="truncate text-xs font-semibold text-[#e6edf3]" title={repoStatus.canonical_root}>
        {repoStatus.name}
      </span>
      {#if branchLabel}
        <span class="rounded bg-[#21262d] border border-[#30363d] px-1.5 py-0.5 font-mono-code text-[11px] text-[#e6edf3]">
          {branchLabel}
        </span>
      {/if}
      {#if repoStatus.head_commit}
        <span class="hidden md:inline font-mono-code text-[11px] text-[#b1bac4]">
          {repoStatus.head_commit.short_hash}
        </span>
      {/if}
      <span
        class={dirtyCount > 0
          ? 'rounded bg-[#f59e0b] px-1.5 py-0.5 text-[11px] font-semibold text-slate-950'
          : 'rounded bg-[#047857] px-1.5 py-0.5 text-[11px] font-semibold text-white'}
      >
        {dirtyCount > 0
          ? formatMessage(es.repoBar.dirtyBadge, { count: dirtyCount })
          : es.repoBar.cleanBadge}
      </span>
      {#if effectiveIndexState}
        <span class={`rounded px-1.5 py-0.5 text-[11px] font-semibold ${indexBadgeClass}`}>
          {es.indexState[effectiveIndexState]}
        </span>
      {/if}
    </div>
  {/if}

  <div class="ml-auto flex items-center gap-1.5">
    {#if repoStatus && effectiveIndexState === 'not_indexed'}
      <button
        type="button"
        disabled={activeJob?.status === 'running'}
        class="rounded bg-[#047857] px-2.5 py-1 text-xs font-semibold text-white hover:bg-[#059669] disabled:opacity-50"
        onclick={() => onStartReindex('full')}
      >
        {es.repoBar.indexNow}
      </button>
    {:else if repoStatus && effectiveIndexState !== 'indexing'}
      <button
        type="button"
        class="rounded border border-[#30363d] bg-[#21262d] px-2 py-1 text-xs font-medium text-[#e6edf3] hover:bg-[#30363d]"
        onclick={() => onStartReindex(effectiveIndexState === 'stale' ? 'full' : 'incremental')}
      >
        {effectiveIndexState === 'stale' ? es.repoBar.reindexFull : es.repoBar.reindex}
      </button>
    {/if}

    {#if activeRecentEntry}
      <button
        type="button"
        class="rounded border border-[#7f1d1d] bg-[#450a0a] px-2 py-1 text-xs font-medium text-[#fecaca] hover:bg-[#7f1d1d] hover:text-white"
        onclick={() => onRequestRemove(activeRecentEntry)}
      >
        {es.repoBar.removeFromApp}
      </button>
    {/if}

    <button
      type="button"
      class="rounded border border-[#30363d] bg-[#21262d] px-2 py-1 text-xs font-medium text-[#e6edf3] hover:bg-[#30363d]"
      onclick={onToggleHelp}
    >
      {es.repoBar.shortcutsButton}
    </button>
  </div>
</header>
