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
  if (!(await rerankerAvailable())) throw new EvidenceError('RERANKER_UNAVAILABLE');
  const files = [source.tokenizer, source.model];
  if (
    files.some(
      ({ url, sha256, bytes }) =>
        !url.startsWith('https://') || !/^[0-9a-f]{64}$/.test(sha256) || !(bytes > 0)
    )
  )
    throw new EvidenceError('INVALID_REQUEST');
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
  const handle = await request(native.openReranker(model, tokenizer));
  return {
    async score(question, passages) {
      if (!question.trim() || question.length > 1024 || !passages.length || passages.length > 25)
        throw new EvidenceError('INVALID_QUERY');
      return request(native.scorePairs(handle, question, [...passages]));
    },
    async close() {
      await request(native.closeReranker(handle));
    },
  };
}
