# Expo Evidence Kit · native development

Private development package. The Expo Modules API exposes a bounded synthetic vector benchmark, a text probe and Rust cosine similarity through Swift and Kotlin. Full evidence ranking is still standalone. The Expo template notice is preserved in EXPO-TEMPLATE-LICENSE.

## Build locally

From the repository root, generate native artifacts first. Install the Rust targets for the requested platforms and use cargo-ndk for Android as described in [validation](../../docs/VALIDATION.md). Re-run after Rust API or implementation changes. Generated binaries and bindings are ignored by Git.

```sh
export ANDROID_NDK_HOME="$HOME/Library/Android/sdk/ndk/27.1.12297006"
tools/build-mobile.sh all
cd packages/expo-evidence-kit
```

Use `ios` or `android` instead of `all` for a single platform. The included Android ABIs are arm64-v8a, armeabi-v7a and x86_64. The iOS XCFramework includes arm64 device and arm64/x86_64 simulator slices.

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

## Benchmark playground

The example starts a 10K comparison on launch. Pick a size to start a new run or tap **Run again** to reverse the engine order. Set `EXPO_PUBLIC_BENCH_SIZE` to 1000, 10000, 100000 or 250000 before starting Metro to change the initial size. **Stop** and backgrounding request cancellation between batches. The TypeScript reference intentionally runs on the JS thread and may briefly delay touches.

The dashboard verifies five ordered top-five lists before showing metrics. See [methodology](../../docs/VALIDATION.md#mobile-comparison) and the [Android video](../../docs/demo/mobile.mp4). The benchmark API is a synthetic workload and does not index user documents.

## Diagnostic

```ts
import { cosineSimilarity, probeAsync } from 'expo-evidence-kit';

const score = await cosineSimilarity([1, 0, 0], [0.8, 0.6, 0]);
const result = await probeAsync('INV-418 · Київ · שלום · 🧾');
```

The playground checks the returned platform against React Native and compares the echoed text exactly. It verifies cosine similarity and the dimension mismatch rejection before every benchmark. Jest tests cover the JS wrapper with a mock. Device checks exercise module discovery, native dispatch and serialization.
