import { probeAsync } from 'expo-evidence-kit';
import { useEffect, useState } from 'react';
import { Platform, Pressable, StyleSheet, Text, View } from 'react-native';

const sample = 'INV-418 · Київ · שלום · 🧾';

export default function App() {
  const [attempt, setAttempt] = useState(0);
  const [status, setStatus] = useState('Checking…');

  useEffect(() => {
    let active = true;
    setStatus('Checking…');
    probeAsync(sample)
      .then(({ platform, text }) => {
        if (!active) return;
        const passed = platform === Platform.OS && text === sample;
        setStatus(passed ? 'Round trip passed' : 'Unexpected native response');
      })
      .catch((error) => {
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
        <Text style={styles.title}>Native module</Text>
        <Text style={styles.copy}>
          Send a sample through the native module and check that every character returns unchanged.
        </Text>
        <View style={styles.card}>
          <Text selectable style={styles.copy}>
            {sample}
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
