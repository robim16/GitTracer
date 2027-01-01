<script lang="ts">
  import { es, formatMessage } from '../i18n';
  import {
    DIFF_TRUNCATION_BYTE_LIMIT,
    DIFF_TRUNCATION_LINE_LIMIT,
    displayFilePath,
    formatRenameLabel,
    pairSideBySideLines,
    truncateCommitDiff,
  } from '../services/diffUtils';
  import type { CommitDiff, CommitSummary, DiffLine, DiffViewMode } from '../types/ipc';

  interface Props {
    commitSummary: CommitSummary | null;
    commitDiff: CommitDiff | null;
    diffViewMode: DiffViewMode;
    expandedFull: boolean;
    isLoading: boolean;
    onSetViewMode: (mode: DiffViewMode) => void;
    onExpandFull: () => void;
  }

  let {
    commitSummary,
    commitDiff,
    diffViewMode,
    expandedFull,
    isLoading,
    onSetViewMode,
    onExpandFull,
  }: Props = $props();

  const truncated = $derived(
    commitDiff ? truncateCommitDiff(commitDiff, expandedFull) : null,
  );

  function lineBgClass(kind: DiffLine['kind']): string {
    switch (kind) {
      case 'addition':
        return 'bg-[#12261e] text-[#7ee787]';
      case 'deletion':
        return 'bg-[#2d1418] text-[#ffa198]';
      case 'header':
        return 'bg-[#162336] text-[#79c0ff]';
      default:
        return 'bg-transparent text-[#e6edf3]';
    }
  }

  function linePrefix(kind: DiffLine['kind']): string {
    switch (kind) {
      case 'addition':
        return '+';
      case 'deletion':
        return '-';
      default:
        return ' ';
    }
  }

  function fileBadgeClass(changeType: string): string {
    switch (changeType) {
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

  function fileBadgeText(changeType: string): string {
    switch (changeType) {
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
</script>

<section class="flex h-full min-h-0 flex-col bg-[#0d1117]" aria-label={es.diff.title}>
  {#if isLoading}
    <div class="flex h-full items-center justify-center p-6 text-xs text-[#b1bac4]">
      {es.diff.loading}
    </div>
  {:else if !commitSummary || !commitDiff || !truncated}
    <div class="flex h-full flex-col items-center justify-center p-8 text-center">
      <h2 class="text-sm font-semibold text-[#e6edf3]">{es.emptyState.selectCommitTitle}</h2>
      <p class="mt-1 max-w-md text-xs text-[#b1bac4]">{es.emptyState.selectCommitDescription}</p>
    </div>
  {:else}
    <!-- Commit Metadata Header -->
    <div class="border-b border-[#30363d] bg-[#161b22] px-4 py-2.5">
      <div class="flex flex-wrap items-start justify-between gap-2">
        <div class="min-w-0 flex-1">
          <div class="flex flex-wrap items-center gap-2">
            <span class="font-mono-code text-xs font-semibold text-[#79c0ff]">
              {commitSummary.hash.slice(0, 12)}
            </span>
            {#if commitSummary.is_merge}
              <span class="rounded bg-[#6d28d9] px-1.5 py-0.5 text-[10px] font-semibold text-white">
                {es.timeline.mergeBadge}
              </span>
            {/if}
            {#if !commitDiff.parent_hash}
              <span class="rounded bg-[#334155] px-1.5 py-0.5 text-[10px] font-semibold text-white">
                {es.diff.rootCommit}
              </span>
            {/if}
          </div>
          <h2 class="mt-1 text-sm font-semibold text-[#e6edf3]">{commitSummary.message_subject}</h2>
          {#if commitSummary.message_body}
            <p class="mt-1 whitespace-pre-wrap text-xs text-[#b1bac4]">{commitSummary.message_body}</p>
          {/if}
          <div class="mt-1.5 flex flex-wrap items-center gap-3 text-[11px] text-[#b1bac4]">
            <span>{commitSummary.author_name} &lt;{commitSummary.author_email}&gt;</span>
            <span class="font-mono-code">{commitSummary.authored_at}</span>
            <span class="font-mono-code text-[#e6edf3]">
              {formatMessage(es.diff.filesLabel, { count: commitDiff.files.length })}
            </span>
            <span class="font-mono-code text-[#7ee787]">
              {formatMessage(es.diff.additionsLabel, { count: commitDiff.total_additions })}
            </span>
            <span class="font-mono-code text-[#ffa198]">
              {formatMessage(es.diff.deletionsLabel, { count: commitDiff.total_deletions })}
            </span>
          </div>
        </div>

        <div class="inline-flex shrink-0 rounded border border-[#30363d] bg-[#0d1117] p-0.5 text-xs">
          <button
            type="button"
            class={diffViewMode === 'unified'
              ? 'rounded bg-[#0369a1] px-2.5 py-1 font-semibold text-white'
              : 'rounded px-2.5 py-1 font-medium text-[#b1bac4] hover:text-[#e6edf3]'}
            onclick={() => onSetViewMode('unified')}
          >
            {es.diff.modeUnified}
          </button>
          <button
            type="button"
            class={diffViewMode === 'side-by-side'
              ? 'rounded bg-[#0369a1] px-2.5 py-1 font-semibold text-white'
              : 'rounded px-2.5 py-1 font-medium text-[#b1bac4] hover:text-[#e6edf3]'}
            onclick={() => onSetViewMode('side-by-side')}
          >
            {es.diff.modeSideBySide}
          </button>
        </div>
      </div>
    </div>

    {#if truncated.isTruncated}
      <div
        class="flex flex-wrap items-center justify-between gap-2 border-b border-[#d97706] bg-[#2b2111] px-4 py-2 text-xs text-[#fde68a]"
        role="status"
      >
        <div>
          <span class="mr-2 rounded bg-[#f59e0b] px-1.5 py-0.5 font-semibold text-slate-950">
            {es.diff.truncatedTitle}
          </span>
          <span>
            {formatMessage(es.diff.truncatedDescription, {
              lines: truncated.totalLines,
              kb: Math.max(1, Math.round(truncated.totalBytes / 1024)),
              maxLines: DIFF_TRUNCATION_LINE_LIMIT,
              maxKb: Math.round(DIFF_TRUNCATION_BYTE_LIMIT / 1024),
            })}
          </span>
        </div>
        <button
          type="button"
          class="shrink-0 rounded bg-[#f59e0b] px-2.5 py-1 font-semibold text-slate-950 hover:bg-[#fbbf24]"
          onclick={onExpandFull}
        >
          {es.diff.showFullDiff}
        </button>
      </div>
    {/if}

    <!-- Diff Body -->
    <div class="min-h-0 flex-1 overflow-auto p-3 space-y-3">
      {#if truncated.files.length === 0}
        <p class="text-xs text-[#b1bac4]">{es.diff.noChanges}</p>
      {:else}
        {#each truncated.files as file (`${file.old_path ?? ''}:${file.new_path ?? ''}`)}
          <article class="overflow-hidden rounded border border-[#30363d] bg-[#0d1117]">
            <div class="flex flex-wrap items-center justify-between gap-2 border-b border-[#30363d] bg-[#161b22] px-3 py-1.5">
              <div class="flex min-w-0 items-center gap-2">
                <span class={`shrink-0 rounded px-1.5 py-0.5 text-[10px] font-semibold ${fileBadgeClass(file.change_type)}`}>
                  {fileBadgeText(file.change_type)}
                </span>
                <span class="truncate font-mono-code text-xs font-medium text-[#e6edf3]">
                  {displayFilePath(file)}
                </span>
                {#if file.change_type === 'rename' && file.old_path && file.new_path}
                  <span class="hidden sm:inline rounded bg-[#f59e0b] px-1.5 py-0.5 font-mono-code text-[10px] font-semibold text-slate-950">
                    {formatMessage(es.diff.renameHeader, {
                      oldPath: file.old_path,
                      newPath: file.new_path,
                    })}
                  </span>
                {/if}
              </div>

              <div class="flex items-center gap-2 font-mono-code text-[11px]">
                <span class="text-[#7ee787]">
                  {formatMessage(es.diff.additionsLabel, { count: file.additions })}
                </span>
                <span class="text-[#ffa198]">
                  {formatMessage(es.diff.deletionsLabel, { count: file.deletions })}
                </span>
              </div>
            </div>

            {#if file.is_binary}
              <p class="px-3 py-2 text-xs text-[#b1bac4]">{es.diff.binaryFile}</p>
            {:else if file.hunks.length === 0}
              <p class="px-3 py-2 text-xs text-[#b1bac4]">
                {#if file.change_type === 'rename' && file.old_path && file.new_path}
                  {formatRenameLabel(file.old_path, file.new_path)} — {es.diff.emptyFileChange}
                {:else}
                  {es.diff.emptyFileChange}
                {/if}
              </p>
            {:else if diffViewMode === 'unified'}
              <div class="overflow-x-auto font-mono-code text-xs leading-5">
                {#each file.hunks as hunk (hunk.header)}
                  <div class="bg-[#162336] px-3 py-0.5 text-[11px] text-[#79c0ff]">
                    {hunk.header}
                  </div>
                  {#each hunk.lines as line, idx (`${idx}:${line.old_lineno ?? ''}:${line.new_lineno ?? ''}`)}
                    <div class={`flex whitespace-pre ${lineBgClass(line.kind)}`}>
                      <span class="w-11 shrink-0 select-none border-r border-[#21262d] px-1.5 text-right text-[11px] text-[#8b949e]">
                        {line.old_lineno ?? ''}
                      </span>
                      <span class="w-11 shrink-0 select-none border-r border-[#21262d] px-1.5 text-right text-[11px] text-[#8b949e]">
                        {line.new_lineno ?? ''}
                      </span>
                      <span class="w-5 shrink-0 select-none text-center">{linePrefix(line.kind)}</span>
                      <span class="pr-3">{line.content}</span>
                    </div>
                  {/each}
                {/each}
              </div>
            {:else}
              <div class="overflow-x-auto font-mono-code text-xs leading-5">
                <div class="grid grid-cols-2 border-b border-[#30363d] bg-[#161b22] text-[10px] font-semibold uppercase tracking-wide text-[#b1bac4]">
                  <div class="border-r border-[#30363d] px-3 py-1">{es.diff.colOld}</div>
                  <div class="px-3 py-1">{es.diff.colNew}</div>
                </div>
                {#each file.hunks as hunk (hunk.header)}
                  <div class="bg-[#162336] px-3 py-0.5 text-[11px] text-[#79c0ff]">
                    {hunk.header}
                  </div>
                  {#each pairSideBySideLines(hunk.lines) as row, idx (`${idx}`)}
                    <div class="grid grid-cols-2 border-b border-[#161b22]">
                      <div class={`flex min-w-0 whitespace-pre border-r border-[#30363d] ${row.left ? lineBgClass(row.left.kind) : 'bg-[#0b0e14]'}`}>
                        <span class="w-10 shrink-0 select-none border-r border-[#21262d] px-1 text-right text-[11px] text-[#8b949e]">
                          {row.left?.old_lineno ?? ''}
                        </span>
                        <span class="px-2 overflow-x-auto">{row.left?.content ?? ''}</span>
                      </div>
                      <div class={`flex min-w-0 whitespace-pre ${row.right ? lineBgClass(row.right.kind) : 'bg-[#0b0e14]'}`}>
                        <span class="w-10 shrink-0 select-none border-r border-[#21262d] px-1 text-right text-[11px] text-[#8b949e]">
                          {row.right?.new_lineno ?? ''}
                        </span>
                        <span class="px-2 overflow-x-auto">{row.right?.content ?? ''}</span>
                      </div>
                    </div>
                  {/each}
                {/each}
              </div>
            {/if}
          </article>
        {/each}
      {/if}
    </div>
  {/if}
</section>
