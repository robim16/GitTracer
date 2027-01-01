<script lang="ts">
  import { es, formatMessage } from '../i18n';
  import { formatRenameLabel } from '../services/diffUtils';
  import type { TimelineCommitItem } from '../stores/repoSessionController';
  import type {
    ChangeType,
    IndexedFileSummary,
    ModuleSummary,
    OwnershipSummary,
    SelectionMode,
  } from '../types/ipc';

  const PAGE_SIZE = 100;

  interface Props {
    selectionMode: SelectionMode;
    indexedFiles: IndexedFileSummary[];
    selectedFilePath: string | null;
    followRenames: boolean;
    hasMultipleLineages: boolean;
    modules: ModuleSummary[];
    selectedModuleName: string | null;
    ownershipSummary: OwnershipSummary | null;
    items: TimelineCommitItem[];
    selectedCommitHash: string | null;
    isLoading: boolean;
    onChangeMode: (mode: SelectionMode) => void;
    onSelectFile: (path: string) => void;
    onToggleFollowRenames: (enabled: boolean) => void;
    onSelectModule: (moduleName: string) => void;
    onSelectCommit: (commitHash: string) => void;
  }

  let {
    selectionMode,
    indexedFiles,
    selectedFilePath,
    followRenames,
    hasMultipleLineages,
    modules,
    selectedModuleName,
    ownershipSummary,
    items,
    selectedCommitHash,
    isLoading,
    onChangeMode,
    onSelectFile,
    onToggleFollowRenames,
    onSelectModule,
    onSelectCommit,
  }: Props = $props();

  let filterText = $state('');
  let visibleLimit = $state(PAGE_SIZE);

  // Reset pagination when target selection changes.
  $effect(() => {
    void selectionMode;
    void selectedFilePath;
    void selectedModuleName;
    visibleLimit = PAGE_SIZE;
  });

  const filteredFiles = $derived.by(() => {
    const q = filterText.trim().toLowerCase();
    if (!q) return indexedFiles;
    return indexedFiles.filter((f) => f.current_path.toLowerCase().includes(q));
  });

  const filteredModules = $derived.by(() => {
    const q = filterText.trim().toLowerCase();
    if (!q) return modules;
    return modules.filter(
      (m) => m.name.toLowerCase().includes(q) || m.path_prefix.toLowerCase().includes(q),
    );
  });

  const visibleItems = $derived(items.slice(0, visibleLimit));
  const remainingCount = $derived(Math.max(0, items.length - visibleItems.length));

  function changeBadgeClass(kind: ChangeType): string {
    switch (kind) {
      case 'add':
        return 'bg-[#047857] text-white';
      case 'del':
        return 'bg-[#b91c1c] text-white';
      case 'rename':
        return 'bg-[#f59e0b] text-slate-950';
      default:
        return 'bg-[#0369a1] text-white';
    }
  }

  function changeLetter(kind: ChangeType): string {
    switch (kind) {
      case 'add':
        return es.timeline.changeAdd;
      case 'del':
        return es.timeline.changeDel;
      case 'rename':
        return es.timeline.changeRename;
      default:
        return es.timeline.changeMod;
    }
  }

  function changeTitle(kind: ChangeType): string {
    switch (kind) {
      case 'add':
        return es.timeline.changeAddTitle;
      case 'del':
        return es.timeline.changeDelTitle;
      case 'rename':
        return es.timeline.changeRenameTitle;
      default:
        return es.timeline.changeModTitle;
    }
  }

  function formatShortDate(iso: string): string {
    return iso.slice(0, 10);
  }
</script>

<section
  class="flex h-full min-h-0 flex-col border-r border-[#30363d] bg-[#161b22]"
  aria-label={es.timeline.title}
>
  <!-- Mode Switch -->
  <div class="flex items-center justify-between gap-2 border-b border-[#30363d] px-2.5 py-2">
    <div class="inline-flex rounded border border-[#30363d] bg-[#0d1117] p-0.5 text-xs">
      <button
        type="button"
        class={selectionMode === 'file'
          ? 'rounded bg-[#0369a1] px-2.5 py-1 font-semibold text-white'
          : 'rounded px-2.5 py-1 font-medium text-[#b1bac4] hover:text-[#e6edf3]'}
        onclick={() => onChangeMode('file')}
      >
        {es.timeline.modeFile}
      </button>
      <button
        type="button"
        class={selectionMode === 'module'
          ? 'rounded bg-[#0369a1] px-2.5 py-1 font-semibold text-white'
          : 'rounded px-2.5 py-1 font-medium text-[#b1bac4] hover:text-[#e6edf3]'}
        onclick={() => onChangeMode('module')}
      >
        {es.timeline.modeModule}
      </button>
    </div>

    <span class="font-mono-code text-[11px] text-[#b1bac4]">
      {formatMessage(es.timeline.commitsCount, { count: items.length })}
    </span>
  </div>

  <!-- Target Selector -->
  <div class="space-y-2 border-b border-[#30363d] px-2.5 py-2">
    <input
      type="text"
      bind:value={filterText}
      placeholder={es.timeline.filterPlaceholder}
      class="w-full rounded border border-[#30363d] bg-[#0d1117] px-2 py-1 text-xs text-[#e6edf3] placeholder:text-[#8b949e]"
    />

    {#if selectionMode === 'file'}
      <div class="space-y-1.5">
        <label for="gt-file-select" class="block text-[11px] font-medium text-[#b1bac4]">
          {es.timeline.selectFileLabel}
        </label>
        <select
          id="gt-file-select"
          value={selectedFilePath ?? ''}
          onchange={(e) => onSelectFile((e.currentTarget as HTMLSelectElement).value)}
          class="w-full rounded border border-[#30363d] bg-[#0d1117] px-2 py-1 font-mono-code text-xs text-[#e6edf3]"
        >
          {#if filteredFiles.length === 0}
            <option value="">{es.emptyState.noFilesTitle}</option>
          {:else}
            {#each filteredFiles as file (file.file_id)}
              <option value={file.current_path}>
                {file.current_path}{file.is_deleted ? ` (${es.timeline.deletedBadge})` : ''}
              </option>
            {/each}
          {/if}
        </select>

        <label class="flex items-center gap-2 text-xs text-[#e6edf3]">
          <input
            type="checkbox"
            checked={followRenames}
            onchange={(e) => onToggleFollowRenames((e.currentTarget as HTMLInputElement).checked)}
            class="h-3.5 w-3.5 accent-[#0284c7]"
          />
          <span>{es.timeline.followRenames}</span>
        </label>

        {#if hasMultipleLineages}
          <p class="rounded border border-[#d97706] bg-[#2b2111] px-2 py-1 text-[11px] text-[#fde68a]">
            {es.timeline.multipleLineagesNote}
          </p>
        {/if}
      </div>
    {:else}
      <div class="space-y-1.5">
        <label for="gt-module-select" class="block text-[11px] font-medium text-[#b1bac4]">
          {es.timeline.selectModuleLabel}
        </label>
        <select
          id="gt-module-select"
          value={selectedModuleName ?? ''}
          onchange={(e) => onSelectModule((e.currentTarget as HTMLSelectElement).value)}
          class="w-full rounded border border-[#30363d] bg-[#0d1117] px-2 py-1 font-mono-code text-xs text-[#e6edf3]"
        >
          {#if filteredModules.length === 0}
            <option value="">{es.emptyState.noModulesTitle}</option>
          {:else}
            {#each filteredModules as mod (mod.module_id)}
              <option value={mod.name}>
                {mod.name} ({mod.commit_count})
              </option>
            {/each}
          {/if}
        </select>
      </div>
    {/if}

    {#if ownershipSummary && ownershipSummary.authors.length > 0}
      <div class="rounded border border-[#30363d] bg-[#0d1117] p-2">
        <div class="mb-1 flex items-center justify-between text-[11px]">
          <span class="font-semibold text-[#e6edf3]">{es.timeline.authorsTitle}</span>
          <span class="font-mono-code text-[#b1bac4]">
            {formatMessage(es.timeline.commitsCount, { count: ownershipSummary.total_commits })}
          </span>
        </div>
        <ul class="space-y-1">
          {#each ownershipSummary.authors.slice(0, 4) as author (author.author_email)}
            <li class="flex items-center justify-between gap-2 text-[11px]">
              <span class="truncate text-[#e6edf3]" title={author.author_email}>
                {author.display_name}
              </span>
              <span class="shrink-0 font-mono-code text-[#79c0ff]">
                {Math.round(author.commit_share_pct)}%
              </span>
            </li>
          {/each}
        </ul>
      </div>
    {/if}
  </div>

  <!-- Commit List -->
  <div class="min-h-0 flex-1 overflow-y-auto">
    {#if isLoading}
      <div class="p-4 text-xs text-[#b1bac4]">{es.diff.loading}</div>
    {:else if visibleItems.length === 0}
      <div class="p-4">
        <p class="text-xs font-semibold text-[#e6edf3]">{es.emptyState.noCommitsTitle}</p>
        <p class="mt-1 text-xs text-[#b1bac4]">{es.emptyState.noCommitsDescription}</p>
      </div>
    {:else}
      <ul class="divide-y divide-[#21262d]" role="listbox" aria-label={es.timeline.title}>
        {#each visibleItems as item (item.hash)}
          <li role="option" aria-selected={item.hash === selectedCommitHash}>
            <button
              type="button"
              class={`w-full px-2.5 py-2 text-left transition-colors ${
                item.hash === selectedCommitHash
                  ? 'border-l-2 border-[#38bdf8] bg-[#1c2838]'
                  : 'border-l-2 border-transparent hover:bg-[#1c222d]'
              }`}
              onclick={() => onSelectCommit(item.hash)}
            >
              <div class="flex items-center gap-1.5">
                {#if item.changeType}
                  <span
                    class={`inline-flex h-4 w-4 shrink-0 items-center justify-center rounded text-[10px] font-bold ${changeBadgeClass(item.changeType)}`}
                    title={changeTitle(item.changeType)}
                  >
                    {changeLetter(item.changeType)}
                  </span>
                {/if}
                <span class="font-mono-code text-[11px] font-semibold text-[#79c0ff]">
                  {item.shortHash}
                </span>
                <span class="ml-auto font-mono-code text-[10px] text-[#b1bac4]">
                  {formatShortDate(item.authoredAtUtc)}
                </span>
              </div>

              <div class="mt-1 truncate text-xs font-medium text-[#e6edf3]" title={item.subject}>
                {item.subject}
              </div>

              <div class="mt-1 flex flex-wrap items-center gap-1.5 text-[10px]">
                <span class="truncate text-[#b1bac4]">{item.authorName}</span>
                {#if item.isMerge}
                  <span class="rounded bg-[#6d28d9] px-1.5 py-0.5 font-semibold text-white">
                    {es.timeline.mergeBadge}
                  </span>
                {/if}
                {#if item.crossModule}
                  <span class="rounded bg-[#0369a1] px-1.5 py-0.5 font-semibold text-white">
                    {es.timeline.crossModuleBadge}
                  </span>
                {/if}
              </div>

              {#if item.changeType === 'rename' && item.oldPathAtCommit && item.pathAtCommit}
                <div class="mt-1.5">
                  <span class="inline-block max-w-full truncate rounded bg-[#f59e0b] px-1.5 py-0.5 font-mono-code text-[10px] font-semibold text-slate-950">
                    {formatRenameLabel(item.oldPathAtCommit, item.pathAtCommit)}
                  </span>
                </div>
              {/if}
            </button>
          </li>
        {/each}
      </ul>

      {#if remainingCount > 0}
        <div class="border-t border-[#30363d] p-2">
          <button
            type="button"
            class="w-full rounded border border-[#30363d] bg-[#21262d] px-2 py-1.5 text-xs font-medium text-[#e6edf3] hover:bg-[#30363d]"
            onclick={() => (visibleLimit += PAGE_SIZE)}
          >
            {formatMessage(es.timeline.loadMore, {
              count: Math.min(PAGE_SIZE, remainingCount),
              shown: visibleItems.length,
              total: items.length,
            })}
          </button>
        </div>
      {/if}
    {/if}
  </div>
</section>
