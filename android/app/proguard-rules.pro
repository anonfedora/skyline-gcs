# UniFFI / JNA: keep the generated bindings and JNA's reflective entry points.
-keep class uniffi.skyline_core.** { *; }
-keep class com.sun.jna.** { *; }
-keepclassmembers class * extends com.sun.jna.** { public *; }
-dontwarn java.awt.**

# Raw JNI entry points called from Rust by name.
-keep class com.skyline.gcs.core.NativeBridge { native <methods>; }

# usb-serial-for-android probes drivers reflectively.
-keep class com.hoho.android.usbserial.driver.** { *; }

# MapLibre
-keep class org.maplibre.android.** { *; }
-dontwarn org.maplibre.android.**

# Filament / SceneView
-keep class com.google.android.filament.** { *; }

# DJI flavor (MSDK V5 requires its own rules; see DJI docs)
-keep class dji.** { *; }
-keep class com.dji.** { *; }
-dontwarn dji.**
