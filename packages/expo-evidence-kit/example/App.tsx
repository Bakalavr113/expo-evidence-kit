import type { Citation, SearchResult } from 'expo-evidence-kit';
import { sources, workspaces, change, openLibrary, librarySearch, type Library } from './library';
import { useEffect, useRef, useState } from 'react';
import {
  View,
  AppState,
  Alert,
  Text,
  Pressable,
  TextInput,
  ScrollView,
  StyleSheet,
  StatusBar,
  ActivityIndicator,
  KeyboardAvoidingView,
  Platform,
} from 'react-native';
import { SafeAreaProvider, useSafeAreaInsets } from 'react-native-safe-area-context';
import { Glass } from './Glass';
import { storageProbe } from './storageProbe';
import { memoryProbe } from './memoryProbe';
import BenchmarkScreen from './BenchmarkScreen';

const ink = '#111e38',
  green = '#1359c3',
  muted = '#465a74';
const title = (code: string) => sources.find(([key]) => key === code)?.[1];
function Button({
  label,
  action,
  light = false,
}: {
  label: string;
  action: () => void;
  light?: boolean;
}) {
  return (
    <Pressable
      accessibilityRole="button"
      onPress={action}
      style={({ pressed }) => [s.button, light && s.light, pressed && { opacity: 0.65 }]}>
      <Text style={[s.action, light && { color: green }]}>{label}</Text>
    </Pressable>
  );
}

function Library({
  workspace,
  switchSpace,
  compare,
}: {
  workspace: string;
  switchSpace: () => void;
  compare: () => void;
}) {
  const insets = useSafeAreaInsets();
  const ref = useRef<Library | null>(null);
  const [removed, setRemoved] = useState<Pick<Citation, 'id' | 'revision'>[]>([]);
  const [generation, refresh] = useState(0);
  const [searching, setSearching] = useState(false);
  const [hits, setHits] = useState<Citation[]>([]);
  const [status, setStatus] = useState<SearchResult['status']>();
  const [query, setQuery] = useState('');
  const [ready, setReady] = useState(false);
  const [error, setError] = useState('');
  const [editing, setEditing] = useState<Citation>();
  const [draft, setDraft] = useState('');
  const [busy, setBusy] = useState(false);
  const [elapsed, setElapsed] = useState(0);
  useEffect(() => {
    let active = true;
    async function load() {
      const index = await openLibrary(workspace);
      if (!active) {
        await index.close();
        return;
      }
      ref.current = index;
      setReady(true);
    }
    load().catch((e) => {
      if (active) setError(String(e));
    });
    return () => {
      active = false;
      void ref.current?.close().catch(() => {});
      ref.current = null;
    };
  }, [workspace]);
  useEffect(() => {
    const sub = AppState.addEventListener('change', (state) => {
      if (state === 'active') refresh((n) => n + 1);
    });
    return () => sub.remove();
  }, []);
  useEffect(() => {
    if (!ready || !ref.current) return;
    const controller = new AbortController();
    const start = performance.now();
    setHits([]);
    setSearching(true);
    librarySearch(ref.current, workspace, query, controller.signal)
      .then((result) => {
        if (controller.signal.aborted) return;
        setHits(result.hits);
        setStatus(result.status);
        setRemoved(result.removed);
        setElapsed(performance.now() - start);
        setError('');
      })
      .catch((e) => {
        if (!controller.signal.aborted) setError(String(e));
      })
      .finally(() => {
        if (!controller.signal.aborted) setSearching(false);
      });
    return () => controller.abort();
  }, [generation, ready, workspace, query]);

  async function mutate(item: Pick<Citation, 'id' | 'revision'>, text?: string | null) {
    if (!ref.current || busy) return;
    setBusy(true);
    setError('');
    try {
      await change(ref.current, workspace, item, text);
      setHits([]);
      setRemoved([]);
      setSearching(true);
      setEditing(undefined);
      setQuery(item.id);
      refresh((n) => n + 1);
    } catch (error) {
      setError(String(error));
    } finally {
      setBusy(false);
    }
  }
  return (
    <KeyboardAvoidingView
      style={{
        flex: 1,
        backgroundColor: '#f2f6ff',
        experimental_backgroundImage:
          'linear-gradient(145deg, #c0e8ff 0%, #e1dcff 32%, #f5f8ff 62%, #bdebe5 100%)',
      }}
      behavior={Platform.OS === 'ios' ? 'padding' : undefined}>
      <StatusBar barStyle="dark-content" />
      <ScrollView
        keyboardShouldPersistTaps="handled"
        contentContainerStyle={[
          s.page,
          { paddingTop: insets.top + 16, paddingBottom: insets.bottom + 112 },
        ]}>
        <View style={s.row}>
          <View style={s.brand}>
            <View style={s.logo}>
              <View style={s.stroke} />
              <View style={[s.stroke, { width: 11 }]} />
            </View>
            <Text style={s.name}>Evidence</Text>
          </View>
          <View style={s.badge}>
            <View style={s.dot} />
            <Text style={s.online}>ON DEVICE</Text>
          </View>
        </View>
        {editing ? (
          <View style={{ gap: 18 }}>
            <Text style={s.heading}>{title(editing.id)}</Text>
            <Text style={s.caption}>
              {workspace} / {editing.code || editing.id} / Revision {editing.revision}
            </Text>
            <TextInput
              accessibilityLabel="Section text"
              multiline
              value={draft}
              onChangeText={setDraft}
              maxLength={3000}
              style={[s.input, { minHeight: 180, textAlignVertical: 'top', lineHeight: 26 }]}
            />
            <Text style={s.caption}>
              Saved on this device. A new revision replaces the current source.
            </Text>
            {!busy && <Button label="Save revision" action={() => mutate(editing, draft)} />}
            {!busy && editing.id === 'INV-418' && !draft.includes('14 days') && (
              <Button
                light
                label="Apply 14-day terms"
                action={() => setDraft(draft.replace(/\d+ days/, '14 days'))}
              />
            )}
            {!busy && (
              <Pressable
                accessibilityRole="button"
                onPress={() =>
                  Alert.alert(
                    'Delete ' + (editing.code || editing.id) + '?',
                    'This removes the source from ' +
                      workspace +
                      ' searches. You can restore the sample later.',
                    [
                      { text: 'Cancel', style: 'cancel' },
                      {
                        text: 'Delete',
                        style: 'destructive',
                        onPress: () => mutate(editing, null),
                      },
                    ]
                  )
                }>
                <Text style={[s.link, { color: '#ac283b', textAlign: 'center', padding: 10 }]}>
                  Delete source
                </Text>
              </Pressable>
            )}
            {!busy && (
              <Button
                light
                label="Cancel"
                action={() => {
                  setEditing(undefined);
                  setError('');
                }}
              />
            )}
          </View>
        ) : (
          <>
            <View style={s.row}>
              <Text style={s.heading}>Library</Text>
              <Glass>
                <Pressable
                  accessibilityRole="button"
                  accessibilityLabel="Switch workspace"
                  disabled={busy}
                  onPress={switchSpace}
                  style={s.account}>
                  <Text style={s.link}>{workspace} ⇄</Text>
                </Pressable>
              </Glass>
            </View>
            <Glass style={s.search}>
              <View style={s.lens}>
                <View style={s.handle} />
              </View>
              <TextInput
                style={s.field}
                placeholder="Find a word or code"
                placeholderTextColor={muted}
                value={query}
                onChangeText={(q) => {
                  setQuery(q);
                  if (ready) setError('');
                }}
                maxLength={200}
                autoCorrect={false}
                autoCapitalize="none"
                returnKeyType="search"
              />
              {!!query && (
                <Pressable
                  accessibilityLabel="Clear search"
                  onPress={() => setQuery('')}
                  hitSlop={12}>
                  <Text style={s.link}>Clear</Text>
                </Pressable>
              )}
            </Glass>
            <View style={s.chips}>
              {(workspace === 'Purchasing'
                ? ['PO-A7', 'PO-127', 'Tuesday']
                : [sources[0][0], 'payment', 'Київ']
              ).map((term) => (
                <Pressable
                  key={term}
                  onPress={() => setQuery(term)}
                  style={[s.chip, term === query && { backgroundColor: '#b6d6ff' }]}>
                  <Text style={s.link}>{term}</Text>
                </Pressable>
              ))}
            </View>
            <View style={s.row}>
              <Text style={s.kicker}>
                {query.trim() ? 'RESULTS' : 'SOURCES'} / {hits.length}
              </Text>
              <Text style={s.caption}>
                {query.trim()
                  ? 'SQLite + Rust · ' + elapsed.toFixed(2) + ' ms'
                  : 'SQLite + Rust · Tap to edit'}
              </Text>
            </View>
            {(!ready || searching) && !error && <ActivityIndicator color={green} />}
            {ready && !searching && !hits.length && !error && (
              <Text style={s.body}>No current source. Try an exact word or code.</Text>
            )}
            {!searching &&
              !busy &&
              removed
                .filter((row) => !query.trim() || query.toUpperCase().includes(row.id))
                .map((row) => (
                  <View key={row.id} style={s.card}>
                    <Text style={s.kicker}>
                      {row.id} · DELETED · REV {row.revision}
                    </Text>
                    <Text style={s.caption}>Previous revisions excluded from {workspace}.</Text>
                    <Button light label="Restore original sample" action={() => mutate(row)} />
                  </View>
                ))}
            {!searching && status === 'candidates' && (
              <Text style={s.caption}>Related text. Not verified as an answer.</Text>
            )}
            {!searching && status === 'supported' && (
              <Text style={s.caption}>Exact code match in the current revision.</Text>
            )}
            {hits.map((hit, i) => (
              <Pressable
                accessibilityRole="button"
                key={hit.id}
                onPress={() => {
                  setEditing(hit);
                  setDraft(hit.quote);
                }}
                style={({ pressed }) => [s.card, i === 0 && s.hero, pressed && { opacity: 0.8 }]}>
                <View style={s.row}>
                  <Text style={[s.kicker, { color: i === 0 ? '#c5f8ff' : green }]}>
                    {hit.code || hit.id} · REV {hit.revision}
                  </Text>
                  <Text style={{ fontSize: 20, color: i === 0 ? 'white' : green }}>↗</Text>
                </View>
                <Text style={[s.title, i === 0 && { color: 'white' }]}>{title(hit.id)}</Text>
                <Text numberOfLines={3} style={[s.body, i === 0 && { color: '#edf6ff' }]}>
                  {hit.quote}
                </Text>
              </Pressable>
            ))}
          </>
        )}
        {!!error && <Text style={{ color: '#a23425' }}>{error}</Text>}
      </ScrollView>
      {!editing && !busy && <Dock action={compare} bench={false} />}
    </KeyboardAvoidingView>
  );
}

function Dock({ action, bench }: { action: () => void; bench: boolean }) {
  const { bottom } = useSafeAreaInsets();
  return (
    <Glass dark={bench} style={[s.dock, { bottom: bottom + 10 }]}>
      {['Library', 'Compare'].map((name, i) => {
        const selected = bench === (i === 1);
        const color = selected ? (bench ? '#9dfbde' : green) : bench ? 'white' : ink;
        return (
          <Pressable
            key={name}
            accessibilityRole="tab"
            accessibilityState={{ selected }}
            onPress={selected ? undefined : action}
            style={[s.tab, selected && { backgroundColor: bench ? '#ffffff21' : '#3873ec20' }]}>
            <View style={{ flexDirection: 'row', alignItems: 'flex-end', gap: 2 }}>
              {[0, 1, 2].map((n) => (
                <View
                  key={n}
                  style={{
                    width: 4,
                    height: i ? [8, 17, 13][n] : 17,
                    backgroundColor: color,
                    borderRadius: 2,
                    transform: [{ rotate: !i && n === 2 ? '-12deg' : '0deg' }],
                  }}
                />
              ))}
            </View>
            <Text style={{ fontWeight: '600', color, fontSize: 13 }}>{name}</Text>
          </Pressable>
        );
      })}
    </Glass>
  );
}

function MemoryRun() {
  const [message, setMessage] = useState('Starting memory check…');
  useEffect(() => {
    const controller = new AbortController();
    const probe = process.env.EXPO_PUBLIC_STORAGE_PROBE === '1' ? storageProbe : memoryProbe;
    probe(controller.signal, setMessage).catch((error) => {
      console.error('E05 probe failed', String(error));
      if (!controller.signal.aborted) setMessage(String(error));
    });
    return () => controller.abort();
  }, []);
  return (
    <View style={{ flex: 1, padding: 28, justifyContent: 'center', backgroundColor: '#edf6ff' }}>
      <Text style={s.heading}>Memory check</Text>
      <Text style={s.body}>{message}</Text>
    </View>
  );
}
function CodeRun() {
  const [message, setMessage] = useState('Running checks…');
  useEffect(() => {
    const run =
      process.env.EXPO_PUBLIC_GATE_PROBE === '1'
        ? import('./gateProbe').then(({ gateProbe }) => gateProbe(setMessage))
        : import('./codeProbe').then(({ codeProbe }) => codeProbe());
    run.then(setMessage).catch((error) => setMessage(String(error)));
  }, []);
  return (
    <View style={{ flex: 1, justifyContent: 'center', padding: 32, backgroundColor: 'white' }}>
      <Text style={s.heading}>{message}</Text>
    </View>
  );
}

export default function App() {
  if (process.env.EXPO_PUBLIC_CODE_PROBE === '1' || process.env.EXPO_PUBLIC_GATE_PROBE === '1')
    return <CodeRun />;
  if (process.env.EXPO_PUBLIC_MEMORY_PROBE === '1' || process.env.EXPO_PUBLIC_STORAGE_PROBE === '1')
    return <MemoryRun />;
  return (
    <SafeAreaProvider>
      <Main />
    </SafeAreaProvider>
  );
}
function Main() {
  // QA builds that set EXPO_PUBLIC_BENCH_SIZE open the comparison directly, so the
  // benchmark can run on a device without manual navigation.
  const [bench, setBench] = useState(Boolean(process.env.EXPO_PUBLIC_BENCH_SIZE));
  const [space, setSpace] = useState('Hotel');
  if (bench)
    return (
      <View style={{ flex: 1, backgroundColor: '#081c24' }}>
        <BenchmarkScreen />
        <Dock action={() => setBench(false)} bench />
      </View>
    );
  return (
    <Library
      key={space}
      workspace={space}
      switchSpace={() => setSpace(workspaces[(workspaces.indexOf(space) + 1) % workspaces.length])}
      compare={() => setBench(true)}
    />
  );
}

const s = StyleSheet.create({
  page: {
    paddingTop: 62,
    paddingHorizontal: 21,
    paddingBottom: 24,
    gap: 13,
    maxWidth: 650,
    width: '100%',
    alignSelf: 'center',
  },
  row: { flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between' },
  brand: { flexDirection: 'row', alignItems: 'center', gap: 9 },
  logo: {
    backgroundColor: green,
    width: 31,
    height: 31,
    borderRadius: 9,
    justifyContent: 'center',
    paddingLeft: 8,
    gap: 5,
  },
  stroke: { height: 3, width: 16, borderRadius: 2, backgroundColor: '#ffffff' },
  name: { fontWeight: '800', fontSize: 19, letterSpacing: -0.6, color: ink },
  badge: { flexDirection: 'row', alignItems: 'center', gap: 6 },
  dot: { width: 7, height: 7, borderRadius: 4, backgroundColor: '#22a476' },
  online: { fontSize: 10, fontWeight: '800', letterSpacing: 1.2, color: green },
  heading: { fontSize: 36, fontWeight: '700', letterSpacing: -1.4, color: ink, marginVertical: 6 },
  account: { paddingHorizontal: 16, paddingVertical: 13 },
  link: { fontSize: 14, fontWeight: '600', color: green },
  input: { backgroundColor: 'white', padding: 16, borderRadius: 16, fontSize: 17, color: ink },
  search: {
    borderRadius: 30,
    paddingHorizontal: 17,
    flexDirection: 'row',
    gap: 13,
    alignItems: 'center',
  },
  lens: { width: 15, height: 15, borderRadius: 9, borderColor: green, borderWidth: 2 },
  handle: {
    width: 7,
    height: 2,
    position: 'absolute',
    backgroundColor: green,
    transform: [{ rotate: '45deg' }],
    right: -6,
    bottom: -3,
  },
  field: { flex: 1, color: ink, fontSize: 16, minHeight: 52 },
  chips: { flexDirection: 'row', gap: 9, marginBottom: 10 },
  chip: {
    borderRadius: 20,
    borderWidth: 1,
    borderColor: '#ffffffaa',
    backgroundColor: '#ffffff75',
    paddingVertical: 8,
    paddingHorizontal: 14,
  },
  kicker: { fontSize: 11, fontWeight: '800', letterSpacing: 1.1, color: muted },
  caption: { fontSize: 13, color: muted, lineHeight: 19 },
  card: {
    padding: 20,
    backgroundColor: '#ffffffcf',
    borderRadius: 28,
    borderCurve: 'continuous',
    borderColor: '#ffffff',
    borderWidth: 1,
    gap: 6,
    boxShadow: '0 5px 16px rgba(20,35,100,0.05)',
  },
  hero: {
    backgroundColor: '#194c9b',
    experimental_backgroundImage: 'linear-gradient(125deg, #173f82, #3252b0 60%, #515ac1)',
    borderColor: '#ffffff80',
  },
  title: { fontSize: 21, fontWeight: '700', letterSpacing: -0.5, color: ink },
  body: { color: muted, fontSize: 15, lineHeight: 22 },
  button: { backgroundColor: green, borderRadius: 30, padding: 17, alignItems: 'center' },
  light: { backgroundColor: '#ffffffab' },
  action: { fontSize: 16, color: 'white', fontWeight: '700' },
  dock: {
    position: 'absolute',
    alignSelf: 'center',
    flexDirection: 'row',
    padding: 5,
    width: '74%',
    maxWidth: 360,
  },
  tab: { flex: 1, borderRadius: 30, gap: 4, paddingVertical: 9, alignItems: 'center' },
});
