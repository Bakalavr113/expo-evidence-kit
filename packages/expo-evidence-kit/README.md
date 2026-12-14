# Expo Evidence Kit · native development

Private development package. The only native API at this stage is a transport diagnostic. The Rust retrieval engine is still standalone. The Expo template notice is preserved in EXPO-TEMPLATE-LICENSE.

## Build locally

From this folder with Node 22.13.0, Xcode and CocoaPods for iOS or Java 21 and the Android SDK for Android, run the following. The package prepare script compiles the TypeScript entry point. The example references the parent package via a local file dependency.

```sh
npm ci
npm run lint
CI=1 npm test -- --runInBand --watchman=false
cd example
npm ci
npm run check
npm run ios
# Or, on Android
npm run android
```

The first native run generates the example platform projects. Use a development build for this custom module. Rebuild after changing Swift or Kotlin. Run `npm run build` in the parent package to watch TypeScript changes during development.

## Diagnostic

```ts
import { probeAsync } from 'expo-evidence-kit';

const result = await probeAsync('INV-418 · Київ · שלום · 🧾');
```

The playground checks the returned platform against React Native and compares the echoed text exactly. Expect “Round trip passed” on launch and after pressing “Run again”. Jest tests cover the JS wrapper with a mock. Device checks exercise module discovery, native dispatch and serialization.
