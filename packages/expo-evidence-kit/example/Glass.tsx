import { GlassView, isGlassEffectAPIAvailable, isLiquidGlassAvailable } from 'expo-glass-effect';
import { Platform, StyleSheet, View, type ViewProps } from 'react-native';

const nativeGlass =
  Platform.OS === 'ios' && isGlassEffectAPIAvailable() && isLiquidGlassAvailable();

export function Glass({ style, children, dark = false }: ViewProps & { dark?: boolean }) {
  if (nativeGlass)
    return (
      <GlassView
        colorScheme={dark ? 'dark' : 'light'}
        glassEffectStyle="regular"
        style={[styles.edge, style]}>
        {children}
      </GlassView>
    );
  return <View style={[styles.edge, styles.frost, dark && styles.dark, style]}>{children}</View>;
}
const styles = StyleSheet.create({
  edge: { borderRadius: 32, borderCurve: 'continuous' },
  frost: {
    backgroundColor: 'rgba(255,255,255,0.94)',
    borderColor: 'white',
    borderWidth: 1,
    boxShadow: '0 6px 25px rgba(40,70,130,0.13)',
  },
  dark: { backgroundColor: '#1c3547', borderColor: '#416077' },
});
