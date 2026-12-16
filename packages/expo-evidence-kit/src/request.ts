import type { Reply } from './ExpoEvidenceKitModule';

export class EvidenceError extends Error {
  constructor(
    public readonly code: string,
    public readonly index?: number
  ) {
    super(
      code === 'INVALID_CODE_PREFIX'
        ? 'Code prefix must contain one or more ASCII letters, digits, hyphens or underscores'
        : code
    );
  }
}

/** Native calls return failures as values, so codes survive the bridge unchanged. */
export async function request<T>(result: Reply<T>): Promise<T> {
  const reply = await result;
  if ('error' in reply) throw new EvidenceError(reply.error, reply.index);
  return reply.value;
}
