package com.skyline.gcs.settings

/** Pure Kotlin (no Android deps) so stick maths is unit-testable on the JVM. */
enum class StickMode { MODE1, MODE2 }

/** Expo and stick scale per pilot level. Throttle is never scaled. */
enum class RatePreset(val expo: Float, val scale: Float) { BEGINNER(0.45f, 0.5f), NORMAL(0.3f, 0.8f), EXPERT(0.15f, 1.0f) }
