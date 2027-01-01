export interface ShortcutEventLike {
  key: string;
  ctrlKey: boolean;
  metaKey: boolean;
  altKey: boolean;
  target: EventTarget | null;
}

export interface ShortcutHandlers {
  onToggleHelp: () => void;
  onEscape: () => void;
  onNextCommit: () => void;
  onPrevCommit: () => void;
  onToggleDiffMode: () => void;
}

/** Checks whether the keyboard event originated from a text-entry control. */
export function isEditableTarget(target: EventTarget | null): boolean {
  if (!target || typeof target !== 'object') {
    return false;
  }
  const el = target as { tagName?: unknown; isContentEditable?: unknown };
  if (el.isContentEditable === true) {
    return true;
  }
  if (typeof el.tagName === 'string') {
    const tag = el.tagName.toUpperCase();
    return tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT';
  }
  return false;
}

/** Dispatches global desktop shortcuts while respecting text input focus and modifier keys. */
export function handleGlobalShortcut(
  event: ShortcutEventLike,
  handlers: ShortcutHandlers,
): boolean {
  if (event.key === 'Escape') {
    handlers.onEscape();
    return true;
  }

  if (event.ctrlKey || event.metaKey || event.altKey) {
    return false;
  }

  if (isEditableTarget(event.target)) {
    return false;
  }

  switch (event.key) {
    case '?':
      handlers.onToggleHelp();
      return true;
    case 'j':
    case 'ArrowDown':
      handlers.onNextCommit();
      return true;
    case 'k':
    case 'ArrowUp':
      handlers.onPrevCommit();
      return true;
    case 'v':
      handlers.onToggleDiffMode();
      return true;
    default:
      return false;
  }
}
