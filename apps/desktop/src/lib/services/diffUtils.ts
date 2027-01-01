import { es, formatMessage } from '../i18n';
import type { CommitDiff, DiffFileEntry, DiffLine } from '../types/ipc';

export const DIFF_TRUNCATION_LINE_LIMIT = 500;
export const DIFF_TRUNCATION_BYTE_LIMIT = 102_400; // 100 KB

export interface SideBySideRow {
  left?: DiffLine;
  right?: DiffLine;
}

export interface TruncatedDiffResult {
  files: DiffFileEntry[];
  isTruncated: boolean;
  shownLines: number;
  totalLines: number;
  totalBytes: number;
}

/** Formats an explicit rename label (`old_path → new_path`). */
export function formatRenameLabel(oldPath: string, newPath: string): string {
  return formatMessage(es.timeline.renameLabel, { oldPath, newPath });
}

/** Returns the best display path for a `DiffFileEntry`. */
export function displayFilePath(file: DiffFileEntry): string {
  if (file.change_type === 'rename' && file.old_path && file.new_path) {
    return formatRenameLabel(file.old_path, file.new_path);
  }
  return file.new_path ?? file.old_path ?? '';
}

/** Determines whether a `CommitDiff` exceeds the fast-preview rendering threshold. */
export function exceedsDiffThreshold(
  diff: CommitDiff,
  maxLines: number = DIFF_TRUNCATION_LINE_LIMIT,
  maxBytes: number = DIFF_TRUNCATION_BYTE_LIMIT,
): boolean {
  return diff.total_lines > maxLines || diff.total_bytes > maxBytes;
}

/** Truncates a `CommitDiff` while preserving file boundaries and hunk headers cleanly. */
export function truncateCommitDiff(
  diff: CommitDiff,
  expandedFull: boolean,
  maxLines: number = DIFF_TRUNCATION_LINE_LIMIT,
  maxBytes: number = DIFF_TRUNCATION_BYTE_LIMIT,
): TruncatedDiffResult {
  if (expandedFull || !exceedsDiffThreshold(diff, maxLines, maxBytes)) {
    return {
      files: diff.files,
      isTruncated: false,
      shownLines: diff.total_lines,
      totalLines: diff.total_lines,
      totalBytes: diff.total_bytes,
    };
  }

  let usedLines = 0;
  let usedBytes = 0;
  const keptFiles: DiffFileEntry[] = [];

  for (const file of diff.files) {
    if (usedLines >= maxLines || usedBytes >= maxBytes) {
      break;
    }

    if (file.is_binary) {
      keptFiles.push(file);
      continue;
    }

    const keptHunks: DiffFileEntry['hunks'] = [];
    for (const hunk of file.hunks) {
      if (usedLines >= maxLines || usedBytes >= maxBytes) {
        break;
      }
      const headerBytes = hunk.header.length + 1;
      usedLines += 1;
      usedBytes += headerBytes;

      const keptLines: DiffLine[] = [];
      for (const line of hunk.lines) {
        const lineBytes = line.content.length + 1;
        if (usedLines + 1 > maxLines || usedBytes + lineBytes > maxBytes) {
          break;
        }
        keptLines.push(line);
        usedLines += 1;
        usedBytes += lineBytes;
      }

      if (keptLines.length > 0) {
        keptHunks.push({ ...hunk, lines: keptLines });
      }
    }

    keptFiles.push({
      ...file,
      hunks: keptHunks,
    });
  }

  return {
    files: keptFiles,
    isTruncated: true,
    shownLines: usedLines,
    totalLines: diff.total_lines,
    totalBytes: diff.total_bytes,
  };
}

/** Pairs sequential deletions and additions inside a hunk for `side-by-side` rendering. */
export function pairSideBySideLines(lines: DiffLine[]): SideBySideRow[] {
  const rows: SideBySideRow[] = [];
  let i = 0;

  while (i < lines.length) {
    const current = lines[i];
    if (!current) {
      i += 1;
      continue;
    }

    if (current.kind === 'context' || current.kind === 'header') {
      rows.push({ left: current, right: current });
      i += 1;
      continue;
    }

    const deletions: DiffLine[] = [];
    const additions: DiffLine[] = [];

    while (i < lines.length && lines[i]?.kind === 'deletion') {
      const line = lines[i];
      if (line) {
        deletions.push(line);
      }
      i += 1;
    }
    while (i < lines.length && lines[i]?.kind === 'addition') {
      const line = lines[i];
      if (line) {
        additions.push(line);
      }
      i += 1;
    }

    const maxLen = Math.max(deletions.length, additions.length);
    for (let j = 0; j < maxLen; j += 1) {
      rows.push({
        left: deletions[j],
        right: additions[j],
      });
    }
  }

  return rows;
}
