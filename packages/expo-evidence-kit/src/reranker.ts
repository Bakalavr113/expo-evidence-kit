import native from './ExpoEvidenceKitModule';
import { EvidenceError, request } from './request';
import type { Gate } from './search';

type RemoteFile = { url: string; sha256: string; bytes: number };
/** An ONNX cross-encoder, its tokenizer and the gate calibrated for exactly this pair. */
export type RerankerModel = { model: RemoteFile; tokenizer: RemoteFile; gate: Gate };

const revision =
  'https://huggingface.co/Horizon-Labs/multilingual-reranker-small/resolve/71cee4be46041e0d204350b57189e5903fe735e1/';

/** The multilingual default, 303 MB in total. Apache-2.0, see the model page for its notice. */
export const compactReranker: RerankerModel = {
  model: {
    url: revision + 'onnx/model_quantized.onnx',
    sha256: 'f913154682468bfe92d6a7e02ed4e994e548c112fddc74452b573b17c949046e',
    bytes: 268407694,
  },
  tokenizer: {
    url: revision + 'tokenizer.json',
    sha256: '7925f638b5444897efe3b4608eed56c1652f0ed39c2662c8302de1bc264c6088',
    bytes: 34363439,
  },
  gate: {
    reranker: 'Horizon-Labs/multilingual-reranker-small',
    kind: 'score',
    threshold: 0.5316220755930532,
  },
};

export interface Reranker {
  /** One relevance score from 0 to 1 per passage. Pass the result to `verify`. */
  score(question: string, passages: readonly string[]): Promise<number[]>;
  /** Frees the model. Pending scores finish first. */
  close(): Promise<void>;
}

/** False unless the app was built with the config plugin option `reranker: true`. */
export function rerankerAvailable(): Promise<boolean> {
  return native.rerankerAvailable();
}

type Flight = {
  key: string;
  handle: Promise<number>;
  users: number;
  listeners: Set<(fraction: number) => void>;
};
let opening: Flight | undefined;

async function load(files: RemoteFile[], onProgress: (fraction: number) => void) {
  await request(native.pruneRerankerCache(files.map((file) => file.sha256)));
  const total = files.reduce((sum, { bytes }) => sum + bytes, 0);
  const paths: string[] = [];
  let done = 0;
  for (const { url, sha256, bytes } of files) {
    const listener = native.addListener('downloadProgress', (progress) => {
      if (progress.url === url) onProgress?.((done + Math.min(progress.received, bytes)) / total);
    });
    try {
      paths.push(await request(native.downloadFile(url, sha256, bytes)));
    } finally {
      listener.remove();
    }
    done += bytes;
    onProgress?.(done / total);
  }
  const [tokenizer, model] = paths;
  try {
    return await request(native.openReranker(model, tokenizer));
  } catch (error) {
    // Neither file is safe to reuse after the runtime rejects the pair.
    await request(native.pruneRerankerCache([]));
    throw error;
  }
}

/**
 * Downloads the files once, checks their SHA-256 and loads the model. The system may clear
 * the cache, so a later call can download again. Ask before using mobile data.
 */
export async function openReranker({
  source = compactReranker,
  onProgress,
}: {
  source?: RerankerModel;
  /** Fraction of all bytes received, from 0 to 1. */
  onProgress?: (fraction: number) => void;
} = {}): Promise<Reranker> {
  const files = [{ ...source.tokenizer }, { ...source.model }];
  if (!(await rerankerAvailable())) throw new EvidenceError('RERANKER_UNAVAILABLE');
  if (
    files.some(
      ({ url, sha256, bytes }) =>
        !url.startsWith('https://') ||
        !/^[0-9a-f]{64}$/.test(sha256) ||
        !Number.isSafeInteger(bytes) ||
        bytes <= 0
    )
  )
    throw new EvidenceError('INVALID_REQUEST');
  const key = JSON.stringify(files.map(({ sha256, bytes }) => [sha256, bytes]));
  if (opening && opening.key !== key) throw new EvidenceError('BUSY');
  if (!opening) {
    const listeners = new Set<(value: number) => void>();
    const handle = load(files, (value) => listeners.forEach((listener) => listener(value)));
    opening = { key, handle, users: 0, listeners };
  }
  const flight = opening;
  if (onProgress) flight.listeners.add(onProgress);
  let handle: number;
  try {
    handle = await flight.handle;
    flight.users++;
  } finally {
    if (onProgress) flight.listeners.delete(onProgress);
    if (opening === flight) opening = undefined;
  }
  let closed = false;
  return {
    async score(question, passages) {
      if (closed) throw new EvidenceError('CLOSED');
      if (!question.trim() || question.length > 1024 || !passages.length || passages.length > 25)
        throw new EvidenceError('INVALID_QUERY');
      return request(native.scorePairs(handle, question, [...passages]));
    },
    async close() {
      if (closed) return;
      closed = true;
      if (--flight.users === 0) await request(native.closeReranker(handle));
    },
  };
}
