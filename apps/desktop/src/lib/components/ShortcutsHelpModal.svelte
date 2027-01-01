<script lang="ts">
  import { es } from '../i18n';

  interface Props {
    onClose: () => void;
  }

  let { onClose }: Props = $props();

  const entries = [
    es.shortcuts.items.help,
    es.shortcuts.items.escape,
    es.shortcuts.items.nextCommit,
    es.shortcuts.items.prevCommit,
    es.shortcuts.items.switchFocus,
    es.shortcuts.items.toggleDiff,
  ];
</script>

<div
  class="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4"
  role="dialog"
  aria-modal="true"
  aria-labelledby="shortcuts-modal-title"
>
  <div class="w-full max-w-md rounded-lg border border-[#30363d] bg-[#161b22] p-4 shadow-2xl">
    <div class="flex items-center justify-between border-b border-[#30363d] pb-2">
      <h2 id="shortcuts-modal-title" class="text-sm font-semibold text-[#e6edf3]">
        {es.shortcuts.title}
      </h2>
      <button
        type="button"
        class="rounded border border-[#30363d] bg-[#21262d] px-2 py-0.5 text-xs font-medium text-[#e6edf3] hover:bg-[#30363d]"
        onclick={onClose}
      >
        {es.shortcuts.closeButton}
      </button>
    </div>

    <ul class="mt-3 divide-y divide-[#21262d] text-xs">
      {#each entries as item (item.key)}
        <li class="flex items-center justify-between gap-3 py-2">
          <span class="text-[#e6edf3]">{item.label}</span>
          <kbd class="shrink-0 rounded border border-[#484f58] bg-[#0d1117] px-2 py-0.5 font-mono-code text-[11px] font-semibold text-[#79c0ff]">
            {item.key}
          </kbd>
        </li>
      {/each}
    </ul>

    <p class="mt-3 text-[11px] text-[#b1bac4]">{es.shortcuts.closeHint}</p>
  </div>
</div>
