import { es, type ErrorCodeKey } from './es';
import type { ErrorEnvelope, StaleReason, UiErrorActionKind, UiErrorState } from '../types/ipc';

export { es };

type Primitive = string | number;

/** Interpolates `{param}` tokens inside a localized Spanish template string. */
export function formatMessage(template: string, params?: Record<string, Primitive>): string {
  if (!params) {
    return template;
  }
  return template.replace(/\{(\w+)\}/g, (match, token: string) => {
    const value = params[token];
    return value !== undefined ? String(value) : match;
  });
}

/** Returns a localized explanation for a `StaleReason`. */
export function translateStaleReason(reason: StaleReason | null | undefined): string {
  if (!reason) {
    return es.staleReason.unknown;
  }
  return es.staleReason[reason] ?? es.staleReason.unknown;
}

function isKnownErrorCode(code: string): code is ErrorCodeKey {
  return Object.prototype.hasOwnProperty.call(es.errors.codes, code);
}

function sanitizeMessage(raw: string): string {
  return raw.replace(/\r?\n/g, ' ').trim().slice(0, 320);
}

function resolveActionForCode(code: string): UiErrorActionKind {
  switch (code) {
    case 'RepoNotFound':
    case 'BareRepositoryUnsupported':
    case 'InvalidPath':
      return 'choose_repo';
    case 'NotIndexed':
      return 'start_index';
    case 'StaleIndexRequiresFull':
    case 'IndexCorrupted':
      return 'start_full_reindex';
    case 'IoError':
    case 'GitError':
      return 'retry';
    default:
      return null;
  }
}

function buildTechnicalHint(envelope: ErrorEnvelope): string | undefined {
  const { code, details } = envelope.error;
  if (code === 'GitError' && details) {
    const gitCode = details['git_code'];
    const klass = details['klass'];
    if (gitCode !== undefined || klass !== undefined) {
      return formatMessage(es.errors.technicalCode, {
        code: `${code} (${String(gitCode ?? '?')}/${String(klass ?? '?')})`,
      });
    }
  }
  return formatMessage(es.errors.technicalCode, { code });
}

/** Checks whether an unknown thrown value conforms to `ErrorEnvelope`. */
export function isErrorEnvelope(value: unknown): value is ErrorEnvelope {
  if (typeof value !== 'object' || value === null) {
    return false;
  }
  const candidate = value as Partial<ErrorEnvelope>;
  return (
    typeof candidate.error === 'object' &&
    candidate.error !== null &&
    typeof candidate.error.code === 'string' &&
    typeof candidate.error.message === 'string'
  );
}

/** Normalizes any IPC rejection into a localized Spanish `UiErrorState` without leaking stacktraces. */
export function translateError(rawError: unknown): UiErrorState {
  if (isErrorEnvelope(rawError)) {
    const code = rawError.error.code;
    if (isKnownErrorCode(code)) {
      const entry = es.errors.codes[code];
      return {
        code,
        title: entry.title,
        message: entry.message,
        technicalHint: buildTechnicalHint(rawError),
        actionKind: resolveActionForCode(code),
      };
    }

    const fallbackMsg = sanitizeMessage(rawError.error.message);
    return {
      code,
      title: es.errors.fallbackTitle,
      message: fallbackMsg || es.errors.fallbackMessage,
      technicalHint: buildTechnicalHint(rawError),
      actionKind: resolveActionForCode(code),
    };
  }

  if (typeof rawError === 'string' && rawError.trim().length > 0) {
    return {
      code: 'UnknownError',
      title: es.errors.fallbackTitle,
      message: sanitizeMessage(rawError),
      actionKind: 'retry',
    };
  }

  if (rawError instanceof Error && rawError.message.trim().length > 0) {
    return {
      code: 'UnknownError',
      title: es.errors.fallbackTitle,
      message: sanitizeMessage(rawError.message),
      actionKind: 'retry',
    };
  }

  return {
    code: 'UnknownError',
    title: es.errors.fallbackTitle,
    message: es.errors.fallbackMessage,
    actionKind: 'retry',
  };
}
