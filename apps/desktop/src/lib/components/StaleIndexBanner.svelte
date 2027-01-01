<script lang="ts">
  import { es, formatMessage, translateStaleReason } from '../i18n';
  import type { IndexMode, StaleReason } from '../types/ipc';

  interface Props {
    staleReason: StaleReason | null;
    isIndexing: boolean;
    onReindex: (mode: IndexMode) => void;
  }

  let { staleReason, isIndexing, onReindex }: Props = $props();

  const requiresFull = $derived(staleReason !== null);
  const reasonText = $derived(translateStaleReason(staleReason));
  const descriptionText = $derived(
    formatMessage(es.staleBanner.description, { reason: reasonText }),
  );
</script>

<div
  class="flex flex-wrap items-center justify-between gap-2 border-b border-[#d97706] bg-[#2b2111] px-3 py-2 text-xs text-[#fde68a]"
  role="alert"
>
  <div class="flex items-center gap-2 min-w-0">
    <span class="shrink-0 rounded bg-[#f59e0b] px-1.5 py-0.5 font-semibold text-slate-950">
      {es.staleBanner.title}
    </span>
    <span class="text-[#fef3c7]">{descriptionText}</span>
  </div>

  <button
    type="button"
    disabled={isIndexing}
    class="shrink-0 rounded bg-[#f59e0b] px-2.5 py-1 font-semibold text-slate-950 hover:bg-[#fbbf24] disabled:opacity-50"
    onclick={() => onReindex(requiresFull ? 'full' : 'incremental')}
  >
    {requiresFull ? es.staleBanner.actionFull : es.staleBanner.actionIncremental}
  </button>
</div>
