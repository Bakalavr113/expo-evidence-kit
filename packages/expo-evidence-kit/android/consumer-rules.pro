# JNA's desktop window handle helpers reference these four AWT types.
# Android uses JNA only to dispatch native calls.
-dontwarn java.awt.Component
-dontwarn java.awt.GraphicsEnvironment
-dontwarn java.awt.HeadlessException
-dontwarn java.awt.Window

# libjnidispatch resolves JNA members by name. JNA looks up the generated
# Rust symbols and structure fields through reflection.
-keep class com.sun.jna.** { *; }
-keepattributes RuntimeVisibleAnnotations
-keep interface expo.modules.evidencekit.rust.** extends com.sun.jna.Library { *; }
-keep class expo.modules.evidencekit.rust.** extends com.sun.jna.Structure { *; }

# ONNX Runtime is optional. When present, its native library looks classes up by name.
-dontwarn ai.onnxruntime.**
-keep class ai.onnxruntime.** { *; }
