package com.skyline.gcs.settings

import android.content.Context
import androidx.datastore.preferences.core.booleanPreferencesKey
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.floatPreferencesKey
import androidx.datastore.preferences.core.intPreferencesKey
import androidx.datastore.preferences.core.stringPreferencesKey
import androidx.datastore.preferences.preferencesDataStore
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.map

private val Context.store by preferencesDataStore("settings")

data class Settings(
    val stickMode: StickMode = StickMode.MODE2,
    val rates: RatePreset = RatePreset.BEGINNER,
    val deadzone: Float = 0.05f,
    val tiltToSteer: Boolean = false,
    val haptics: Boolean = true,
    val sunlightMode: Boolean = false,
    val metric: Boolean = true,
    /** NCAA small-UAS ceiling default (400 ft). Verify against your permit. */
    val ceilingM: Float = 122f,
    val maxDistanceM: Float = 500f,
    val minTerrainClearanceM: Float = 20f,
    val retentionDays: Int = 30,
    val pilotName: String = "",
    val spokenAlerts: Boolean = true,
)

class AppSettings(private val ctx: Context) {
    private object K {
        val stickMode = stringPreferencesKey("stick_mode")
        val rates = stringPreferencesKey("rates")
        val deadzone = floatPreferencesKey("deadzone")
        val tilt = booleanPreferencesKey("tilt")
        val haptics = booleanPreferencesKey("haptics")
        val sunlight = booleanPreferencesKey("sunlight")
        val metric = booleanPreferencesKey("metric")
        val ceiling = floatPreferencesKey("ceiling")
        val maxDist = floatPreferencesKey("max_dist")
        val clearance = floatPreferencesKey("clearance")
        val retention = intPreferencesKey("retention_days")
        val pilot = stringPreferencesKey("pilot")
        val spoken = booleanPreferencesKey("spoken")
    }

    val flow: Flow<Settings> = ctx.store.data.map { p ->
        Settings(
            stickMode = p[K.stickMode]?.let { StickMode.valueOf(it) } ?: StickMode.MODE2,
            rates = p[K.rates]?.let { RatePreset.valueOf(it) } ?: RatePreset.BEGINNER,
            deadzone = p[K.deadzone] ?: 0.05f,
            tiltToSteer = p[K.tilt] ?: false,
            haptics = p[K.haptics] ?: true,
            sunlightMode = p[K.sunlight] ?: false,
            metric = p[K.metric] ?: true,
            ceilingM = p[K.ceiling] ?: 122f,
            maxDistanceM = p[K.maxDist] ?: 500f,
            minTerrainClearanceM = p[K.clearance] ?: 20f,
            retentionDays = p[K.retention] ?: 30,
            pilotName = p[K.pilot] ?: "",
            spokenAlerts = p[K.spoken] ?: true,
        )
    }

    suspend fun update(f: (Settings) -> Settings, current: Settings) {
        val n = f(current)
        ctx.store.edit { p ->
            p[K.stickMode] = n.stickMode.name
            p[K.rates] = n.rates.name
            p[K.deadzone] = n.deadzone
            p[K.tilt] = n.tiltToSteer
            p[K.haptics] = n.haptics
            p[K.sunlight] = n.sunlightMode
            p[K.metric] = n.metric
            p[K.ceiling] = n.ceilingM
            p[K.maxDist] = n.maxDistanceM
            p[K.clearance] = n.minTerrainClearanceM
            p[K.retention] = n.retentionDays
            p[K.pilot] = n.pilotName
            p[K.spoken] = n.spokenAlerts
        }
    }
}
