import { describe, expect, it, vi } from 'vitest';
import { handleGlobalShortcut } from '../lib/services/shortcuts';

function makeHandlers() {
  return {
    onToggleHelp: vi.fn(),
    onEscape: vi.fn(),
    onNextCommit: vi.fn(),
    onPrevCommit: vi.fn(),
    onToggleDiffMode: vi.fn(),
  };
}

describe('handleGlobalShortcut', () => {
  it('triggers ?, j/k, arrow keys, v, and Esc on non-editable targets', () => {
    const handlers = makeHandlers();
    const base = { ctrlKey: false, metaKey: false, altKey: false, target: { tagName: 'BODY' } as unknown as EventTarget };

    expect(handleGlobalShortcut({ ...base, key: '?' }, handlers)).toBe(true);
    expect(handleGlobalShortcut({ ...base, key: 'j' }, handlers)).toBe(true);
    expect(handleGlobalShortcut({ ...base, key: 'ArrowDown' }, handlers)).toBe(true);
    expect(handleGlobalShortcut({ ...base, key: 'k' }, handlers)).toBe(true);
    expect(handleGlobalShortcut({ ...base, key: 'ArrowUp' }, handlers)).toBe(true);
    expect(handleGlobalShortcut({ ...base, key: 'v' }, handlers)).toBe(true);
    expect(handleGlobalShortcut({ ...base, key: 'Escape' }, handlers)).toBe(true);

    expect(handlers.onToggleHelp).toHaveBeenCalledTimes(1);
    expect(handlers.onNextCommit).toHaveBeenCalledTimes(2);
    expect(handlers.onPrevCommit).toHaveBeenCalledTimes(2);
    expect(handlers.onToggleDiffMode).toHaveBeenCalledTimes(1);
    expect(handlers.onEscape).toHaveBeenCalledTimes(1);
  });

  it('ignores single-key shortcuts when focus is inside input/textarea/select, except Escape', () => {
    const handlers = makeHandlers();
    const inputTarget = { tagName: 'INPUT' } as unknown as EventTarget;
    const base = { ctrlKey: false, metaKey: false, altKey: false, target: inputTarget };

    expect(handleGlobalShortcut({ ...base, key: '?' }, handlers)).toBe(false);
    expect(handleGlobalShortcut({ ...base, key: 'j' }, handlers)).toBe(false);
    expect(handleGlobalShortcut({ ...base, key: 'k' }, handlers)).toBe(false);
    expect(handleGlobalShortcut({ ...base, key: 'v' }, handlers)).toBe(false);
    expect(handleGlobalShortcut({ ...base, key: 'Escape' }, handlers)).toBe(true);

    expect(handlers.onToggleHelp).not.toHaveBeenCalled();
    expect(handlers.onNextCommit).not.toHaveBeenCalled();
    expect(handlers.onPrevCommit).not.toHaveBeenCalled();
    expect(handlers.onToggleDiffMode).not.toHaveBeenCalled();
    expect(handlers.onEscape).toHaveBeenCalledTimes(1);
  });

  it('ignores modified keys (Ctrl/Meta/Alt)', () => {
    const handlers = makeHandlers();
    expect(
      handleGlobalShortcut(
        { key: 'j', ctrlKey: true, metaKey: false, altKey: false, target: null },
        handlers,
      ),
    ).toBe(false);
    expect(handlers.onNextCommit).not.toHaveBeenCalled();
  });
});
