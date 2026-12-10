import org.jetbrains.kotlin.gradle.dsl.JvmTarget
import java.util.Properties

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.android)
    alias(libs.plugins.kotlin.compose)
    alias(libs.plugins.ksp)
}

// Release signing: keystore.properties + keystore/ are gitignored, generated once with
// `keytool -genkeypair` and kept outside the repo. Falls back to debug signing (unminified-safe,
// but not for distribution) when a developer/CI machine doesn't have the keystore.
val releaseKeystoreProps = rootProject.file("keystore.properties").let { f ->
    if (f.exists()) Properties().apply { load(f.inputStream()) } else null
}

val rustDir = rootProject.file("../rust")
val rustProfile = (findProperty("rustProfile") as String?) ?: "release"
// CI emulator tests pass -PextraAbi=x86_64; shipped APKs stay arm64-v8a only.
val extraAbi = findProperty("extraAbi") as String?
val jniOut = layout.buildDirectory.dir("rustJniLibs")
val uniffiOut = layout.buildDirectory.dir("generated/uniffi")

android {
    namespace = "com.skyline.gcs"
    compileSdk = 36

    defaultConfig {
        applicationId = "com.skyline.gcs"
        minSdk = 26
        targetSdk = 36
        versionCode = 1
        versionName = "0.1.0"
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        // arm64-v8a only: every phone we target since 2019 is 64-bit; halves native size.
        ndk { abiFilters += listOfNotNull("arm64-v8a", extraAbi) }
        vectorDrawables { useSupportLibrary = true }
    }

    signingConfigs {
        if (releaseKeystoreProps != null) {
            create("release") {
                storeFile = rootProject.file(releaseKeystoreProps.getProperty("storeFile"))
                storePassword = releaseKeystoreProps.getProperty("storePassword")
                keyAlias = releaseKeystoreProps.getProperty("keyAlias")
                keyPassword = releaseKeystoreProps.getProperty("keyPassword")
            }
        }
    }

    flavorDimensions += "vendor"
    productFlavors {
        create("standard") {
            dimension = "vendor"
            isDefault = true
        }
        // DJI MSDK V5 only in this flavor; never in the default build.
        create("dji") {
            dimension = "vendor"
            applicationIdSuffix = ".dji"
            versionNameSuffix = "-dji"
            manifestPlaceholders["djiAppKey"] = (findProperty("DJI_APP_KEY") as String?) ?: "SET_DJI_APP_KEY"
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true        // R8
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            // Real signing when keystore.properties exists (see docs/BUILDING.md § Release signing);
            // debug key otherwise, so a checkout without the keystore still builds (just not publishable).
            signingConfig = signingConfigs.findByName("release") ?: signingConfigs.getByName("debug")
        }
        debug {
            applicationIdSuffix = ".debug"
        }
    }

    sourceSets["main"].jniLibs.srcDir(jniOut)
    sourceSets["main"].java.srcDir(uniffiOut)

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    buildFeatures { compose = true; buildConfig = true }
    packaging {
        jniLibs { useLegacyPackaging = false } // keep .so uncompressed + page-aligned (faster load)
        resources.excludes += setOf("/META-INF/{AL2.0,LGPL2.1}", "META-INF/DEPENDENCIES")
    }
    testOptions { unitTests.isReturnDefaultValues = true }
}

kotlin { compilerOptions { jvmTarget.set(JvmTarget.JVM_17) } }

ksp { arg("room.schemaLocation", "$projectDir/schemas") }

// ---------------------------------------------------------------- Rust integration
// 1) cargo-ndk builds libskyline_core.so for arm64-v8a into build/rustJniLibs
// 2) uniffi-bindgen generates Kotlin from an UNSTRIPPED host build (release .so is stripped,
//    which removes the metadata UniFFI reads) into build/generated/uniffi

val cargoNdk by tasks.registering(Exec::class) {
    group = "rust"
    description = "Build Rust core for Android with cargo-ndk"
    workingDir = rustDir
    inputs.dir(rustDir.resolve("crates"))
    inputs.file(rustDir.resolve("Cargo.toml"))
    outputs.dir(jniOut)
    val args = mutableListOf("cargo", "ndk", "-t", "arm64-v8a")
    if (extraAbi != null) args += listOf("-t", extraAbi)
    args += listOf("--platform", "26", "-o", jniOut.get().asFile.absolutePath, "build", "-p", "core-android")
    if (rustProfile == "release") args += "--release"
    commandLine(args)
}

val uniffiBindings by tasks.registering(Exec::class) {
    group = "rust"
    description = "Generate Kotlin bindings with UniFFI"
    workingDir = rustDir
    inputs.dir(rustDir.resolve("crates/core-android/src"))
    outputs.dir(uniffiOut)
    val hostLib = if (org.gradle.internal.os.OperatingSystem.current().isMacOsX) "libskyline_core.dylib" else "libskyline_core.so"
    commandLine("bash", "-c",
        "cargo build -p core-android && " +
        "cargo run -p core-android --features bindgen --bin uniffi-bindgen -- generate " +
        "--library target/debug/$hostLib --language kotlin --no-format --out-dir ${uniffiOut.get().asFile.absolutePath}")
}

tasks.named("preBuild") { dependsOn(cargoNdk, uniffiBindings) }

dependencies {
    implementation(libs.androidx.core.ktx)
    implementation(libs.androidx.lifecycle.runtime)
    implementation(libs.androidx.lifecycle.viewmodel)
    implementation(libs.androidx.lifecycle.service)
    implementation(libs.androidx.activity.compose)
    implementation(platform(libs.compose.bom))
    implementation(libs.compose.ui)
    implementation(libs.compose.ui.graphics)
    implementation(libs.compose.ui.tooling.preview)
    implementation(libs.compose.material3)
    implementation(libs.compose.icons)
    implementation(libs.navigation.compose)
    implementation(libs.datastore.preferences)
    implementation(libs.work.runtime)
    implementation(libs.room.runtime)
    implementation(libs.room.ktx)
    ksp(libs.room.compiler)
    implementation(libs.okhttp)
    implementation(libs.coroutines.android)
    implementation("${libs.jna.get()}@aar") // UniFFI runtime (Android AAR variant)
    implementation(libs.maplibre)
    implementation(libs.usb.serial)
    implementation(libs.sceneview)

    "djiImplementation"(libs.dji.sdk)
    "djiCompileOnly"(libs.dji.sdk.provided)
    "djiRuntimeOnly"(libs.dji.sdk.network)

    testImplementation(libs.junit)
    testImplementation(libs.coroutines.test)
    androidTestImplementation(libs.androidx.junit)
    androidTestImplementation(libs.espresso)
    androidTestImplementation(platform(libs.compose.bom))
    androidTestImplementation(libs.compose.ui.test.junit4)
    debugImplementation(libs.compose.ui.tooling)
    debugImplementation(libs.compose.ui.test.manifest)
}
