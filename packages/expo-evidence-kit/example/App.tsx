import { cosineSimilarity, probeAsync } from 'expo-evidence-kit';
import { useEffect, useState } from 'react';
import { Platform, Pressable, StyleSheet, Text, View } from 'react-native';

const sample = 'INV-418 · Київ · שלום · 🧾';

export default function App() {
  const [attempt, setAttempt] = useState(0);
  const [status, setStatus] = useState('Checking…');

  useEffect(() => {
    let active = true;
    setStatus('Checking…');
    async function check() {
      const { platform, text } = await probeAsync(sample);
      if (platform !== Platform.OS || text !== sample) throw Error('Native echo failed');
      const score = await cosineSimilarity([1, 0, 0], [0.8, 0.6, 0]);
      if (!(Math.abs(score - 0.8) < 1e-6)) throw Error('Unexpected cosine ' + score);
      const code = await cosineSimilarity([1], [1, 2]).then(
        () => 'accepted',
        (error) => error.code
      );
      if (code !== 'ERR_DIMENSION_MISMATCH') throw Error('Mismatch check failed: ' + code);
      if (active) setStatus('Cosine ' + score.toFixed(6) + '\nDimension mismatch caught');
    }
    check().catch((error) => {
      if (active) setStatus(String(error));
    });
    return () => {
      active = false;
    };
  }, [attempt]);

  return (
    <View style={styles.screen}>
      <View style={styles.content}>
        <Text style={styles.label}>EVIDENCE KIT / {Platform.OS.toUpperCase()}</Text>
        <Text style={styles.title}>Rust similarity</Text>
        <Text style={styles.copy}>
          Compare two vectors in Rust, then verify that vectors of different lengths are rejected.
        </Text>
        <View style={styles.card}>
          <Text selectable style={styles.copy}>
            [1, 0, 0] · [0.8, 0.6, 0]
          </Text>
          <Text accessibilityLiveRegion="polite" testID="probe-status" style={styles.status}>
            {status}
          </Text>
        </View>
        <Pressable
          accessibilityRole="button"
          style={styles.button}
          onPress={() => setAttempt((n) => n + 1)}>
          <Text style={styles.action}>Run again</Text>
        </Pressable>
      </View>
    </View>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: '#10262b', justifyContent: 'center' },
  content: { padding: 24, gap: 18 },
  label: { color: '#78e5bf', letterSpacing: 2, fontWeight: '700' },
  title: { color: '#f6faf9', fontSize: 34, fontWeight: '700' },
  copy: { color: '#cee0dc', fontSize: 17, lineHeight: 25 },
  card: { padding: 20, gap: 12, borderRadius: 18, backgroundColor: '#1c393e' },
  status: { color: '#fff', fontWeight: '600', fontSize: 18 },
  button: { padding: 16, backgroundColor: '#78e5bf', borderRadius: 14 },
  action: { textAlign: 'center', color: '#10262b', fontWeight: '700', fontSize: 16 },
});
