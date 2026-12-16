import { jsBatch, measure, median, verify } from '../../example/benchmark';
import { benchmarkBatch } from '../diagnostics';

jest.mock('expo', () => ({ requireNativeModule: () => ({}) }));

function fixture(index: number) {
  return {
    memory: 12 + index,
    samples: [5, 1, 3, 4, 2].map((milliseconds) => ({
      milliseconds,
      ids: [1, 2, 3, 4, 5].map((i) => String(index * 1000 + i).padStart(6, '0')),
      scores: [1, 1, 0, 0, -1],
    })),
  };
}

test('merges tied winners by ID and sums each query before the median', async () => {
  const update = jest.fn();
  const result = await measure(
    10000,
    async (i) => fixture(i),
    update,
    new AbortController().signal
  );
  expect(result.scan).toBe(30);
  expect(result.memory).toBe(21);
  expect(result.hits[0].map((hit) => hit.id)).toEqual([
    '000001',
    '000002',
    '001001',
    '001002',
    '002001',
  ]);
  expect(update).toHaveBeenLastCalledWith(1);
  const other = JSON.parse(JSON.stringify(result));
  other.hits[0][0].score -= 1e-11;
  verify(result, other);
  other.hits[4][4].score -= 1e-8;
  expect(() => verify(result, other)).toThrow('query 5');
  expect(median([0.3, 1, 0.2])).toBe(0.3);
});

test('rejects invalid batches and cancellation before reporting', async () => {
  for (const i of [-1, 0.5, 250, NaN])
    await expect(benchmarkBatch(i)).rejects.toThrow('Invalid batch');
  const controller = new AbortController();
  const broken = fixture(0);
  broken.samples[3].scores[1] = NaN;
  const notify = jest.fn();
  await expect(measure(1000, async () => broken, notify, controller.signal)).rejects.toThrow(
    'Invalid result'
  );
  await expect(
    measure(
      1000,
      async () => {
        controller.abort();
        return fixture(0);
      },
      notify,
      controller.signal
    )
  ).rejects.toThrow('Stopped');
  expect(notify).not.toHaveBeenCalled();
});

test('generates five ordered deterministic queries on the final batch', async () => {
  const result = await jsBatch(249, async () => 42);
  expect(result.samples).toHaveLength(5);
  for (const sample of result.samples) {
    expect(sample.ids).toHaveLength(5);
    expect(sample.ids.every((id) => Number(id) > 249000 && Number(id) <= 250000)).toBe(true);
    expect(sample.scores).toEqual([...sample.scores].sort((a, b) => b - a));
  }
});

test('matches the Rust reference on query seed 1000005 over the first 1000 vectors', async () => {
  const { samples } = await jsBatch(0, async () => -1);
  expect(samples[4].ids).toEqual(['000039', '000307', '000472', '000236', '000619']);
  expect(samples[4].scores[0]).toBeCloseTo(0.18324664218047576, 10);
});

test('cancellation while waiting for a suspended frame releases the measurement', async () => {
  const controller = new AbortController();
  const frame = jest.spyOn(global, 'requestAnimationFrame').mockReturnValue(42);
  const cancel = jest.spyOn(global, 'cancelAnimationFrame').mockImplementation(() => {});
  try {
    const pending = measure(
      1000,
      async () => fixture(0),
      () => Promise.resolve().then(() => controller.abort()),
      controller.signal
    );
    await expect(pending).rejects.toThrow('Stopped');
    expect(cancel).toHaveBeenCalledWith(42);
  } finally {
    frame.mockRestore();
    cancel.mockRestore();
  }
});

test('fast batches share a frame and total time includes the final wait', async () => {
  let now = 0;
  const clock = jest.spyOn(performance, 'now').mockImplementation(() => now);
  const frame = jest.spyOn(global, 'requestAnimationFrame').mockImplementation(
    (callback) =>
      setTimeout(() => {
        now += 16;
        callback(now);
      }, 0) as unknown as number
  );
  const cancel = jest
    .spyOn(global, 'cancelAnimationFrame')
    .mockImplementation((id) => clearTimeout(id));
  try {
    const result = await measure(
      10000,
      async (i) => fixture(i),
      jest.fn(),
      new AbortController().signal
    );
    expect(result.elapsed).toBe(16);
    expect(result.maxGap).toBe(16);
    expect(frame).toHaveBeenCalledTimes(2);
  } finally {
    cancel.mockRestore();
    frame.mockRestore();
    clock.mockRestore();
  }
});
