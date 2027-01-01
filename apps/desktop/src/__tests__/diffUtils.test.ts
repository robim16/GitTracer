import { describe, expect, it } from 'vitest';
import {
  DIFF_TRUNCATION_BYTE_LIMIT,
  DIFF_TRUNCATION_LINE_LIMIT,
  displayFilePath,
  formatRenameLabel,
  pairSideBySideLines,
  truncateCommitDiff,
} from '../lib/services/diffUtils';
import type { CommitDiff, DiffLine } from '../lib/types/ipc';

function buildLargeDiff(lineCount: number, lineWidth = 10): CommitDiff {
  const lines: DiffLine[] = Array.from({ length: lineCount }, (_, idx) => ({
    kind: idx % 2 === 0 ? 'addition' : 'deletion',
    old_lineno: idx % 2 === 0 ? undefined : idx + 1,
    new_lineno: idx % 2 === 0 ? idx + 1 : undefined,
    content: 'x'.repeat(lineWidth),
  }));
  return {
    api_version: '0.1.0',
    repo_id: 'r1',
    commit_hash: 'abcdef1234567890abcdef1234567890abcdef12',
    is_merge: false,
    total_additions: Math.ceil(lineCount / 2),
    total_deletions: Math.floor(lineCount / 2),
    total_lines: lineCount + 1,
    total_bytes: (lineWidth + 1) * lineCount,
    files: [
      {
        old_path: 'src/big.ts',
        new_path: 'src/big.ts',
        change_type: 'mod',
        additions: Math.ceil(lineCount / 2),
        deletions: Math.floor(lineCount / 2),
        is_binary: false,
        hunks: [
          {
            header: '@@ -1,10 +1,10 @@',
            old_start: 1,
            old_lines: 10,
            new_start: 1,
            new_lines: 10,
            lines,
          },
        ],
      },
    ],
  };
}

describe('diffUtils', () => {
  it('formats explicit rename labels', () => {
    expect(formatRenameLabel('src/old.rs', 'src/new.rs')).toBe('src/old.rs → src/new.rs');
    expect(
      displayFilePath({
        old_path: 'a.txt',
        new_path: 'b.txt',
        change_type: 'rename',
        additions: 1,
        deletions: 1,
        is_binary: false,
        hunks: [],
      }),
    ).toBe('a.txt → b.txt');
  });

  it('truncates diffs exceeding 500 lines and expands when requested', () => {
    const big = buildLargeDiff(DIFF_TRUNCATION_LINE_LIMIT + 120);
    const truncated = truncateCommitDiff(big, false);
    expect(truncated.isTruncated).toBe(true);
    expect(truncated.shownLines).toBeLessThanOrEqual(DIFF_TRUNCATION_LINE_LIMIT);

    const expanded = truncateCommitDiff(big, true);
    expect(expanded.isTruncated).toBe(false);
    expect(expanded.files[0]?.hunks[0]?.lines.length).toBe(DIFF_TRUNCATION_LINE_LIMIT + 120);
  });

  it('truncates diffs exceeding 100 KB even when under 500 lines', () => {
    const wide = buildLargeDiff(50, Math.ceil(DIFF_TRUNCATION_BYTE_LIMIT / 20));
    const truncated = truncateCommitDiff(wide, false);
    expect(truncated.isTruncated).toBe(true);
  });

  it('pairs consecutive deletions and additions for side-by-side layout', () => {
    const lines: DiffLine[] = [
      { kind: 'context', old_lineno: 1, new_lineno: 1, content: 'same' },
      { kind: 'deletion', old_lineno: 2, content: 'old 1' },
      { kind: 'deletion', old_lineno: 3, content: 'old 2' },
      { kind: 'addition', new_lineno: 2, content: 'new 1' },
      { kind: 'context', old_lineno: 4, new_lineno: 3, content: 'tail' },
    ];
    const rows = pairSideBySideLines(lines);
    expect(rows).toHaveLength(4);
    expect(rows[0]?.left?.content).toBe('same');
    expect(rows[1]?.left?.content).toBe('old 1');
    expect(rows[1]?.right?.content).toBe('new 1');
    expect(rows[2]?.left?.content).toBe('old 2');
    expect(rows[2]?.right).toBeUndefined();
    expect(rows[3]?.left?.content).toBe('tail');
  });
});
