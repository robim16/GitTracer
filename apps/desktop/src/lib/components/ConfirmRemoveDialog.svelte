<script lang="ts">
  import { es, formatMessage } from '../i18n';
  import type { RecentRepositoryEntry } from '../types/ipc';

  interface Props {
    entry: RecentRepositoryEntry;
    onCancel: () => void;
    onConfirm: (rootPath: string) => void;
  }

  let { entry, onCancel, onConfirm }: Props = $props();

  const description = $derived(
    formatMessage(es.removeDialog.description, { name: entry.displayName }),
  );
</script>

<div
  class="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4"
  role="dialog"
  aria-modal="true"
  aria-labelledby="remove-dialog-title"
>
  <div class="w-full max-w-md rounded-lg border border-[#30363d] bg-[#161b22] p-4 shadow-2xl">
    <h2 id="remove-dialog-title" class="text-sm font-semibold text-[#e6edf3]">
      {es.removeDialog.title}
    </h2>
    <p class="mt-2 text-xs leading-relaxed text-[#e6edf3]">
      {description}
    </p>
    <p class="mt-2 font-mono-code break-all rounded border border-[#30363d] bg-[#0d1117] px-2 py-1 text-[11px] text-[#b1bac4]">
      {entry.rootPath}
    </p>
    <p class="mt-2 text-xs text-[#7ee787]">
      {es.removeDialog.safeNote}
    </p>

    <div class="mt-4 flex justify-end gap-2">
      <button
        type="button"
        class="rounded border border-[#30363d] bg-[#21262d] px-3 py-1.5 text-xs font-medium text-[#e6edf3] hover:bg-[#30363d]"
        onclick={onCancel}
      >
        {es.removeDialog.cancel}
      </button>
      <button
        type="button"
        class="rounded bg-[#b91c1c] px-3 py-1.5 text-xs font-semibold text-white hover:bg-[#dc2626]"
        onclick={() => onConfirm(entry.rootPath)}
      >
        {es.removeDialog.confirm}
      </button>
    </div>
  </div>
</div>
