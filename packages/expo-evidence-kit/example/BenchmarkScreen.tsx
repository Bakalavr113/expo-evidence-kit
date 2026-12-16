import { Glass } from './Glass';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import {
  benchmarkBatch,
  cosineSimilarity,
  probeAsync,
  residentMB,
} from 'expo-evidence-kit/diagnostics';
import { openDatabaseAsync } from 'expo-sqlite';
import { useEffect, useRef, useState } from 'react';
import {
  AppState,
  Platform,
  Pressable,
  ScrollView,
  StatusBar,
  StyleSheet,
  Text,
  View,
} from 'react-native';
import { jsBatch, measure, median, sizes, verify, type Metrics } from './benchmark';

type Report = { rust: Metrics; js: Metrics; echo: number };
const sample = 'INV-418 · Київ · שלום · 🧾';
const initial = Number(process.env.EXPO_PUBLIC_BENCH_SIZE);

// iOS Release builds can drop JS console output. QA builds that set
// EXPO_PUBLIC_BENCH_SIZE also store each synthetic report in bench-report.db.
async function saveReport(json: string) {
  const db = await openDatabaseAsync('bench-report.db', { useNewConnection: true });
  try {
    await db.execAsync('CREATE TABLE IF NOT EXISTS report (at TEXT NOT NULL, json TEXT NOT NULL)');
    await db.runAsync('INSERT INTO report VALUES (?, ?)', [new Date().toISOString(), json]);
  } finally {
    await db.closeAsync();
  }
}
const mint = '#64edc0',
  gold = '#ffc078',
  white = '#f3fcfa',
  muted = '#abcbca';

async function diagnostics() {
  const { platform, text } = await probeAsync(sample);
  if (platform !== Platform.OS || text !== sample) throw Error('Native echo failed');
  const score = await cosineSimilarity([1, 0, 0], [0.8, 0.6, 0]);
  if (!(Math.abs(score - 0.8) < 1e-6)) throw Error('Unexpected cosine ' + score);
  const code = await cosineSimilarity([1], [1, 2]).then(
    () => '',
    (error) => error.code
  );
  if (code !== 'ERR_DIMENSION_MISMATCH') throw Error('Expected dimension mismatch');
  const times = [];
  for (let i = 0; i < 11; i++) {
    const start = performance.now();
    await probeAsync('ping');
    times.push(performance.now() - start);
  }
  return median(times);
}

function Result({ report }: { report: Report }) {
  const { rust, js, echo } = report;
  const max = Math.max(rust.scan, js.scan, 0.001);
  const mem = (v: number) => (v > 0 ? v.toFixed(1) + ' MB' : 'n/a');
  return (
    <>
      <View style={s.card}>
        <Text style={s.label}>MEDIAN SCAN / LOWER IS BETTER</Text>
        {(
          [
            ['Rust', rust, mint],
            ['TypeScript', js, gold],
          ] as const
        ).map(([name, value, color]) => (
          <View key={name} style={{ gap: 8 }}>
            <View style={s.row}>
              <Text style={s.body}>{name}</Text>
              <Text style={[s.number, { color }]}>{value.scan.toFixed(2)} ms</Text>
            </View>
            <View style={s.track}>
              <View
                style={[s.bar, { width: `${(value.scan / max) * 100}%`, backgroundColor: color }]}
              />
            </View>
          </View>
        ))}
        <Text style={s.good}>✓ All 25 IDs and scores matched</Text>
      </View>
      <View style={{ gap: 9 }}>
        {[
          ['During each run', 'Rust', 'TypeScript'],
          [
            'Total run time',
            (rust.elapsed / 1000).toFixed(2) + ' s',
            (js.elapsed / 1000).toFixed(2) + ' s',
          ],
          ['Longest JS frame gap', rust.maxGap.toFixed(1) + ' ms', js.maxGap.toFixed(1) + ' ms'],
          ['JS gaps over 33 ms', String(rust.late), String(js.late)],
          ['App RSS sample¹', mem(rust.memory), mem(js.memory)],
        ].map(([label, a, b], i) => (
          <View key={label} style={s.row}>
            <Text style={[s.small, { flex: 1 }]}>{label}</Text>
            <Text style={[s.cell, i === 0 && { color: mint }]}>{a}</Text>
            <Text style={[s.cell, i === 0 && { color: gold }]}>{b}</Text>
          </View>
        ))}
        <Text style={s.small}>Expo echo round trip · {echo.toFixed(2)} ms median</Text>
      </View>
    </>
  );
}

export default function App() {
  const insets = useSafeAreaInsets();
  const [count, setCount] = useState(sizes.includes(initial) ? initial : 10000);
  const [attempt, setAttempt] = useState(0);
  const [report, setReport] = useState<Report>();
  const [progress, setProgress] = useState(0);
  const [message, setMessage] = useState('Checking native module…');
  const [running, setRunning] = useState(true);
  const controller = useRef<AbortController | null>(null);
  useEffect(() => {
    const abort = new AbortController();
    controller.current = abort;
    let active = true;
    const sub = AppState.addEventListener('change', (state) => {
      if (state === 'background') abort.abort();
    });
    async function run() {
      const echo = await diagnostics();
      const stage = async (rust: boolean, offset: number) => {
        if (abort.signal.aborted) throw Error('Stopped');
        setMessage(rust ? 'Rust · native worker' : 'TypeScript · JS thread');
        return measure(
          count,
          rust ? benchmarkBatch : (i) => jsBatch(i, residentMB),
          (f) => {
            if (active) setProgress((offset + f) / 2);
          },
          abort.signal
        );
      };
      const first = await stage(attempt % 2 === 0, 0);
      const second = await stage(attempt % 2 !== 0, 1);
      const [rust, js] = attempt % 2 === 0 ? [first, second] : [second, first];
      verify(rust, js);
      if (!active || abort.signal.aborted) throw Error('Stopped');
      setReport({ rust, js, echo });
      const json = JSON.stringify({ count, platform: Platform.OS, rust, js, echo }, (k, v) =>
        k === 'hits' ? undefined : v
      );
      console.info('Evidence benchmark', json);
      if (Number.isFinite(initial)) await saveReport(json);
    }
    const timer = setTimeout(() => {
      run()
        .catch((e) => {
          if (active) setMessage(String(e.message ?? e));
        })
        .finally(() => {
          if (active) setRunning(false);
        });
    }, 350);
    return () => {
      active = false;
      clearTimeout(timer);
      abort.abort();
      sub.remove();
    };
  }, [attempt, count]);
  function start(next: number) {
    if (running) return;
    setProgress(0);
    setMessage('Checking native module…');
    setRunning(true);
    setReport(undefined);
    setCount(next);
    setAttempt((n) => n + 1);
  }
  return (
    <ScrollView
      style={s.screen}
      contentContainerStyle={[
        s.content,
        { paddingTop: insets.top + 16, paddingBottom: insets.bottom + 112 },
      ]}>
      <StatusBar barStyle="light-content" />
      <Text style={s.brand}>
        EVIDENCE KIT / {Platform.OS.toUpperCase()} / {__DEV__ ? 'DEBUG' : 'RELEASE'}
      </Text>
      <Text style={s.title}>Vector search</Text>
      <Text style={s.body}>Exact top 5 · 384 dimensions · 5 queries</Text>
      <Glass dark style={[s.row, { gap: 4, padding: 5 }]}>
        {sizes.map((n) => (
          <Pressable
            accessibilityRole="button"
            accessibilityState={{ selected: n === count, disabled: running }}
            key={n}
            disabled={running}
            style={[s.chip, n === count && s.selected]}
            onPress={() => start(n)}>
            <Text style={[s.good, n !== count && { color: muted }]}>{n / 1000}K</Text>
          </Pressable>
        ))}
      </Glass>
      {report ? (
        <Result report={report} />
      ) : (
        <View style={s.card}>
          <Text style={s.label}>{count.toLocaleString()} VECTORS</Text>
          <Text style={s.number} accessibilityLiveRegion="polite">
            {message}
          </Text>
          <View style={s.track}>
            <View style={[s.bar, { width: `${progress * 100}%`, backgroundColor: mint }]} />
          </View>
          <Text style={s.small}>
            {Math.round(progress * 100)}% · Checking both rankings before reporting
          </Text>
        </View>
      )}
      <Pressable
        accessibilityRole="button"
        style={s.button}
        onPress={() => (running ? controller.current?.abort() : start(count))}>
        <Text style={s.action}>{running ? 'Stop' : 'Run again'}</Text>
      </Pressable>
      <Text style={s.small}>
        1,000 vectors per batch. Total time includes setup, warmups, all five queries, transport,
        merging and frame waits.{'\n'}¹ Highest sampled process memory, shared by both runs.
      </Text>
    </ScrollView>
  );
}
const s = StyleSheet.create({
  screen: {
    flex: 1,
    backgroundColor: '#081c24',
    experimental_backgroundImage: 'linear-gradient(160deg, #163959, #0d1b32 50%, #124252)',
  },
  content: {
    paddingHorizontal: 21,
    paddingTop: 68,
    paddingBottom: 48,
    gap: 16,
    maxWidth: 600,
    width: '100%',
    alignSelf: 'center',
  },
  brand: { color: mint, fontWeight: '700', fontSize: 12, letterSpacing: 1.6 },
  title: { color: white, fontSize: 35, fontWeight: '700' },
  body: { color: white, fontSize: 15 },
  row: { flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center' },
  chip: {
    flex: 1,
    paddingVertical: 13,
    alignItems: 'center',
    borderRadius: 28,
    backgroundColor: 'transparent',
    borderWidth: 1,
    borderColor: '#22444d',
  },
  selected: { borderColor: mint, backgroundColor: '#124341' },
  good: { fontSize: 15, color: mint, fontWeight: '600' },
  card: { backgroundColor: '#112f39', padding: 18, gap: 18, borderRadius: 28 },
  label: { color: muted, fontSize: 12, letterSpacing: 1.1, fontWeight: '700' },
  number: { color: white, fontSize: 20, fontWeight: '700', fontVariant: ['tabular-nums'] },
  track: { height: 10, borderRadius: 8, backgroundColor: '#254651' },
  bar: { height: 10, borderRadius: 8 },
  small: { fontSize: 13, lineHeight: 18, color: muted },
  cell: {
    fontSize: 13,
    width: 81,
    textAlign: 'right',
    fontVariant: ['tabular-nums'],
    color: white,
  },
  button: { backgroundColor: mint, borderRadius: 28, padding: 15 },
  action: { textAlign: 'center', color: '#081c24', fontSize: 16, fontWeight: '700' },
});
