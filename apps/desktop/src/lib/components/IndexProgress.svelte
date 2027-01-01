<script lang="ts">
  import { es, formatMessage } from '../i18n';
  import type { IndexJobInfo } from '../types/ipc';

  interface Props {
    job: IndexJobInfo;
    onRetry: () => void;
    onDismiss: () => void;
  }

  let { job, onRetry, onDismiss }: Props = $props();

  const modeLabel = $derived(
    job.mode === 'full' ? es.indexProgress.modeFull : es.indexProgress.modeIncremental,
  );

  const percent = $derived.by(() => {
    if (job.status === 'completed') return 100;
    if (job.total_commits && job.total_commits > 0) {
      return Math.min(100, Math.max(0, Math.round((job.processed_commits / job.total_commits) * 100)));
    }
    return Math.min(100, Math.max(0, Math.round(job.progress * 100)));
  });

  const counterText = $derived(
    job.total_commits !== null && job.total_commits > 0
      ? formatMessage(es.indexProgress.commitsCounter, {
          processed: job.processed_commits,
          total: job.total_commits,
        })
      : formatMessage(es.indexProgress.commitsIndeterminate, {
          processed: job.processed_commits,
        }),
  );

  const titleText = $derived.by(() => {
    switch (job.status) {
      case 'running':
        return formatMessage(es.indexProgress.titleRunning, { mode: modeLabel });
      case 'completed':
        return es.indexProgress.titleCompleted;
      case 'failed':
        return es.indexProgress.titleFailed;
      case 'cancelled':
        return es.indexProgress.titleCancelled;
    }
  });
</script>

<div
  class="flex flex-wrap items-center gap-3 border-b border-[#30363d] bg-[#161b22] px-3 py-1.5 text-xs"
  role="status"
  aria-live="polite"
>
  <span
    class={job.status === 'failed'
      ? 'inline-flex items-center rounded bg-[#b91c1c] px-1.5 py-0.5 font-semibold text-white'
      : job.status === 'completed'
        ? 'inline-flex items-center rounded bg-[#047857] px-1.5 py-0.5 font-semibold text-white'
        : 'inline-flex items-center rounded bg-[#0369a1] px-1.5 py-0.5 font-semibold text-white'}
  >
    {titleText}
  </span>

  <span class="font-mono-code text-[#e6edf3]">{counterText}</span>

  {#if job.status === 'running'}
    <div class="h-1.5 w-44 overflow-hidden rounded bg-[#21262d]" aria-hidden="true">
      <div
        class="h-full rounded bg-[#38bdf8] transition-all duration-200"
        style={`width: ${percent}%`}
      ></div>
    </div>
    <span class="font-mono-code text-[#b1bac4]">{percent}%</span>
  {/if}

  {#if job.status === 'failed' && job.error}
    <span class="truncate text-[#ffa198]">{job.error}</span>
    <button
      type="button"
      class="ml-auto rounded bg-[#0369a1] px-2.5 py-1 font-medium text-white hover:bg-[#0284c7]"
      onclick={onRetry}
    >
      {es.indexProgress.retry}
    </button>
  {/if}

  {#if job.status !== 'running'}
    <button
      type="button"
      class="ml-auto rounded border border-[#30363d] bg-[#21262d] px-2 py-0.5 font-medium text-[#e6edf3] hover:bg-[#30363d]"
      onclick={onDismiss}
    >
      {es.indexProgress.dismiss}
    </button>
  {/if}
</div>
