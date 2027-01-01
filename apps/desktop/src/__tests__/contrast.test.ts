import { describe, expect, it } from 'vitest';

function channelToLinear(value: number): number {
  const srgb = value / 255;
  return srgb <= 0.03928 ? srgb / 12.92 : ((srgb + 0.055) / 1.055) ** 2.4;
}

function relativeLuminance(hex: string): number {
  const clean = hex.replace('#', '');
  const r = Number.parseInt(clean.slice(0, 2), 16);
  const g = Number.parseInt(clean.slice(2, 4), 16);
  const b = Number.parseInt(clean.slice(4, 6), 16);
  return 0.2126 * channelToLinear(r) + 0.7152 * channelToLinear(g) + 0.0722 * channelToLinear(b);
}

function contrastRatio(fg: string, bg: string): number {
  const l1 = relativeLuminance(fg);
  const l2 = relativeLuminance(bg);
  const lighter = Math.max(l1, l2);
  const darker = Math.min(l1, l2);
  return (lighter + 0.05) / (darker + 0.05);
}

/**
 * Verifies WCAG AA (>= 4.5:1) contrast ratio for every interactive button, badge, chip,
 * and diff text/background token pair used in gitTracer Desktop.
 */
const TOKEN_PAIRS: Array<{ label: string; fg: string; bg: string }> = [
  { label: 'primary text on canvas', fg: '#e6edf3', bg: '#0d1117' },
  { label: 'secondary text on panel', fg: '#b1bac4', bg: '#161b22' },
  { label: 'sky action button', fg: '#ffffff', bg: '#0369a1' },
  { label: 'emerald indexed/add badge', fg: '#ffffff', bg: '#047857' },
  { label: 'amber stale/rename badge', fg: '#020617', bg: '#f59e0b' },
  { label: 'red danger/delete badge', fg: '#ffffff', bg: '#b91c1c' },
  { label: 'violet merge badge', fg: '#ffffff', bg: '#6d28d9' },
  { label: 'slate neutral badge', fg: '#ffffff', bg: '#334155' },
  { label: 'diff addition line', fg: '#7ee787', bg: '#12261e' },
  { label: 'diff deletion line', fg: '#ffa198', bg: '#2d1418' },
  { label: 'diff hunk header', fg: '#79c0ff', bg: '#162336' },
  { label: 'stale banner body text', fg: '#fef3c7', bg: '#2b2111' },
  { label: 'error banner body text', fg: '#fee2e2', bg: '#3b1214' },
];

describe('WCAG AA contrast token matrix', () => {
  for (const pair of TOKEN_PAIRS) {
    it(`${pair.label} meets >= 4.5:1`, () => {
      expect(contrastRatio(pair.fg, pair.bg)).toBeGreaterThanOrEqual(4.5);
    });
  }
});
