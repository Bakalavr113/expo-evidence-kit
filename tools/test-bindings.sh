#!/usr/bin/env bash
# Host smoke tests on macOS with Xcode and the Gradle 9.4.1 distribution.
set -euo pipefail
cd "$(dirname "$0")/.."
: "${GRADLE_HOME:?Set GRADLE_HOME to the Gradle 9.4.1 installation directory}"
tools/generate-bindings.sh
out="$PWD/rust/target"
src="$out/bindings"
swiftc -module-cache-path "$out/swift-cache" \
  -Xcc "-fmodule-map-file=$src/EvidenceKitCoreFFI.modulemap" \
  "$src/EvidenceKitCore.swift" tools/ffi/main.swift "$out/debug/libevidence_ffi.a" \
  -o "$out/swift-smoke"
"$out/swift-smoke"

lib="$GRADLE_HOME/lib"
cp="$lib/kotlin-stdlib-2.3.0.jar:$lib/plugins/jna-5.17.0.jar"
java -cp "$lib/*" org.jetbrains.kotlin.cli.jvm.K2JVMCompiler \
  -no-stdlib -no-reflect -classpath "$cp" -d "$out/kotlin-smoke.jar" \
  "$src/expo/modules/evidencekit/rust/evidence_ffi.kt" tools/ffi/Smoke.kt \
  packages/expo-evidence-kit/android/src/main/java/expo/modules/evidencekit/Lifetime.kt tools/ffi/LifetimeTest.kt
java -Djna.library.path="$out/debug" -cp "$out/kotlin-smoke.jar:$cp" SmokeKt
java -cp "$out/kotlin-smoke.jar:$cp" expo.modules.evidencekit.LifetimeTestKt
