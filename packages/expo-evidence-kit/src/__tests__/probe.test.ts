import { probeAsync } from '../index';

const mockProbe = jest.fn();
jest.mock('expo', () => ({
  requireNativeModule: (name: string) => {
    if (name !== 'ExpoEvidenceKit') throw Error(name);
    return { probeAsync: (text: string) => mockProbe(text) };
  },
}));

test('passes the original multilingual text and native result through', async () => {
  const text = 'INV-418 · Київ · שלום · 🧾';
  const result = { platform: 'android', text };
  mockProbe.mockResolvedValueOnce(result);
  await expect(probeAsync(text)).resolves.toEqual(result);
  expect(mockProbe).toHaveBeenCalledWith(text);
});

test('propagates native failures', async () => {
  mockProbe.mockRejectedValueOnce(new Error('native error'));
  await expect(probeAsync('test')).rejects.toThrow('native error');
});
