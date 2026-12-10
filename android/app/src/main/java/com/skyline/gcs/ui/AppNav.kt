package com.skyline.gcs.ui

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Flight
import androidx.compose.material.icons.filled.History
import androidx.compose.material.icons.filled.Link
import androidx.compose.material.icons.filled.Map
import androidx.compose.material.icons.filled.School
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.VerifiedUser
import androidx.compose.material3.Icon
import androidx.compose.material3.NavigationRail
import androidx.compose.material3.NavigationRailItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.navigation.compose.NavHost
import androidx.navigation.compose.composable
import androidx.navigation.compose.currentBackStackEntryAsState
import androidx.navigation.compose.rememberNavController
import com.skyline.gcs.SkylineApp
import com.skyline.gcs.compliance.ComplianceScreen
import com.skyline.gcs.settings.Settings
import com.skyline.gcs.settings.SettingsScreen
import com.skyline.gcs.ui.connect.ConnectScreen
import com.skyline.gcs.ui.controller.FlightScreen
import com.skyline.gcs.ui.logs.LogsScreen
import com.skyline.gcs.ui.mission.MissionScreen
import com.skyline.gcs.ui.training.TrainingScreen

private data class Dest(val route: String, val label: String, val icon: ImageVector)

private val DESTS = listOf(
    Dest("connect", "Link", Icons.Default.Link),
    Dest("fly", "Fly", Icons.Default.Flight),
    Dest("plan", "Plan", Icons.Default.Map),
    Dest("train", "Train", Icons.Default.School),
    Dest("logs", "Logs", Icons.Default.History),
    Dest("compliance", "Permits", Icons.Default.VerifiedUser),
    Dest("settings", "Settings", Icons.Default.Settings),
)

/** Landscape-first navigation rail: one thumb reach, keeps the map/video area wide. */
@Composable
fun AppNav(app: SkylineApp, settings: Settings) {
    val nav = rememberNavController()
    val entry by nav.currentBackStackEntryAsState()
    Scaffold { pad ->
        Row(Modifier.fillMaxSize().padding(pad)) {
            NavigationRail {
                DESTS.forEach { d ->
                    NavigationRailItem(
                        selected = entry?.destination?.route == d.route,
                        onClick = { nav.navigate(d.route) { launchSingleTop = true; popUpTo("connect") } },
                        icon = { Icon(d.icon, contentDescription = d.label) },
                        label = { Text(d.label) },
                    )
                }
            }
            Box(Modifier.fillMaxSize()) {
                NavHost(nav, startDestination = "connect") {
                    composable("connect") { ConnectScreen(app.core) { nav.navigate("fly") } }
                    composable("fly") { FlightScreen(app.core, settings) }
                    composable("plan") { MissionScreen(app.core, settings) { nav.navigate("fly") } }
                    composable("train") { TrainingScreen(app.core) { nav.navigate("fly") } }
                    composable("logs") { LogsScreen(app.core) }
                    composable("compliance") { ComplianceScreen() }
                    composable("settings") { SettingsScreen(app.settings, settings, app.core) }
                }
            }
        }
    }
}
