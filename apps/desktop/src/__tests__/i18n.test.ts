import { describe, expect, it } from 'vitest';
import { es, formatMessage, translateError, translateStaleReason } from '../lib/i18n';

const REQUIRED_CORE_ERROR_CODES = [
  'InvalidPath',
  'RepoNotFound',
  'BareRepositoryUnsupported',
  'PermissionDenied',
  'IoError',
  'GitError',
  'NotIndexed',
  'StaleIndexRequiresFull',
  'IndexJobInProgress',
  'IndexJobNotFound',
  'IndexCorrupted',
  'UnsupportedSchemaVersion',
  'PathNotFound',
  'CommitNotFound',
  'InvalidCommitHash',
  'InvalidQuery',
  'InvalidDateRange',
  'ModuleNotFound',
  'InvalidModuleConfig',
];

describe('Spanish i18n and error translation', () => {
  it('defines Spanish titles and messages for every desktop-facing CoreError code', () => {
    for (const code of REQUIRED_CORE_ERROR_CODES) {
      const ui = translateError({
        api_version: '0.1.0',
        error: { code, message: 'raw core text' },
      });
      expect(ui.code).toBe(code);
      expect(ui.title.length).toBeGreaterThan(0);
      expect(ui.message.length).toBeGreaterThan(0);
    }
  });

  it('exposes git_code/klass hint for GitError without stacktraces', () => {
    const ui = translateError({
      api_version: '0.1.0',
      error: {
        code: 'GitError',
        message: 'internal libgit2 error',
        details: { git_code: -3, klass: 4 },
      },
    });
    expect(ui.technicalHint).toContain('-3/4');
    expect(ui.actionKind).toBe('retry');
  });

  it('handles unknown error envelopes safely with fallback copy', () => {
    const ui = translateError({
      api_version: '0.1.0',
      error: { code: 'FutureCode', message: 'Mensaje seguro desde Core' },
    });
    expect(ui.title).toBe(es.errors.fallbackTitle);
    expect(ui.message).toBe('Mensaje seguro desde Core');
  });

  it('formats interpolated templates and stale reasons', () => {
    expect(formatMessage(es.diff.additionsLabel, { count: 12 })).toBe('+12');
    expect(translateStaleReason('last_commit_missing')).toBe(es.staleReason.last_commit_missing);
    expect(translateStaleReason(null)).toBe(es.staleReason.unknown);
  });
});
