// Run scripts/build-android.sh first: it puts the Rust library in src/main/jniLibs and the
// generated Kotlin bindings in src/main/java/dev/lysen/not/core.
plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

/** This checkout next to its last release tag, or "dev" without one (CI's shallow checkouts). */
val localVersion: String = providers.exec {
    commandLine("git", "describe", "--tags", "--match", "v[0-9]*")
    isIgnoreExitValue = true
}.standardOutput.asText.get().trim().removePrefix("v").ifEmpty { "dev" }

android {
    namespace = "dev.lysen.not"
    compileSdk = 37

    defaultConfig {
        applicationId = "dev.lysen.not"
        minSdk = 29
        targetSdk = 36
        // A release tag vX.Y.Z makes CI pass -PversionName=X.Y.Z -PversionCode=X·10000 + Y·100 + Z,
        // so every release installs over the last one; local builds stay at 1, and are named after the
        // release they come from ("0.3.0-16-g1a2b3c4": 16 commits past v0.3.0).
        versionCode = (findProperty("versionCode") as String?)?.toInt() ?: 1
        versionName = (findProperty("versionName") as String?) ?: localVersion

        // Where this build goes: "sideload" (GitHub releases, Obtainium; the default) or "play"
        // (-Pstore=play). Play's payments policy doesn't clearly allow linking out to tip the
        // developer, so the Support page (Ko-fi) is only in sideloaded builds.
        val store = (findProperty("store") as String?) ?: "sideload"
        require(store in setOf("sideload", "play")) { "-Pstore is sideload or play, not $store" }
        buildConfigField("String", "STORE", "\"$store\"")
        val support = if (store == "play") "" else (findProperty("supportUrl") as String?).orEmpty()
        buildConfigField("String", "SUPPORT_URL", "\"$support\"")
    }

    // Release signing comes from the environment (CI secrets, or a local keystore):
    // NOT_KEYSTORE (path), NOT_KEYSTORE_PASSWORD, NOT_KEY_ALIAS, NOT_KEY_PASSWORD.
    // Without NOT_KEYSTORE, release builds are left unsigned.
    val keystore = System.getenv("NOT_KEYSTORE")
    signingConfigs {
        if (keystore != null) {
            create("release") {
                storeFile = file(keystore)
                storePassword = System.getenv("NOT_KEYSTORE_PASSWORD")
                keyAlias = System.getenv("NOT_KEY_ALIAS")
                keyPassword = System.getenv("NOT_KEY_PASSWORD")
            }
        }
    }

    buildTypes {
        debug {
            // Its own app ("not dev", src/debug/res) beside the installed release. Classes keep the
            // namespace: dev.lysen.not.dev/dev.lysen.not.MainActivity.
            applicationIdSuffix = ".dev"
        }
        release {
            // R8 would need keep rules for JNA/uniffi; the app is small enough without it.
            isMinifyEnabled = false
            if (keystore != null) signingConfig = signingConfigs.getByName("release")
        }
    }

    // Play builds merge src/play/AndroidManifest.xml over the main one (exact alarm permission).
    if (((findProperty("store") as String?) ?: "sideload") == "play") {
        sourceSets.getByName("debug").manifest.srcFile("src/play/AndroidManifest.xml")
        sourceSets.getByName("release").manifest.srcFile("src/play/AndroidManifest.xml")
    }

    buildFeatures {
        compose = true
        buildConfig = true
    }

    testOptions {
        unitTests {
            isIncludeAndroidResources = true
            all {
                // The core's host build, from scripts/build-android.sh (or `cargo build -p not-ffi --release`).
                it.systemProperty("jna.library.path", rootProject.file("../target/release").absolutePath)
                // Robolectric's Android framework reaches into JDK internals.
                it.jvmArgs("--add-exports=java.base/jdk.internal.ref=ALL-UNNAMED", "--add-opens=java.base/jdk.internal.ref=ALL-UNNAMED")
            }
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

dependencies {
    implementation(platform("androidx.compose:compose-bom:2026.09.00"))
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.compose.animation:animation")
    implementation("androidx.activity:activity-compose:1.13.0")
    implementation("androidx.lifecycle:lifecycle-viewmodel-compose:2.11.0")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.11.0")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.11.0")
    implementation("androidx.glance:glance-appwidget:1.2.0")
    implementation("androidx.work:work-runtime-ktx:2.12.0")
    // Pairing QR codes: CameraX for the viewfinder, ZXing to read and draw codes (no Play services).
    implementation("androidx.camera:camera-camera2:1.6.2")
    implementation("androidx.camera:camera-lifecycle:1.6.2")
    implementation("androidx.camera:camera-compose:1.6.2")
    implementation("com.google.zxing:core:3.5.4")
    // uniffi's Kotlin bindings call into the Rust library through JNA.
    implementation("net.java.dev.jna:jna:5.19.1@aar")
    debugImplementation("androidx.compose.ui:ui-tooling")
    testImplementation("junit:junit:4.13.2")
    // Screen tests on the JVM: Robolectric runs the app, Compose drives the UI, and the real Rust
    // core runs from its host build (target/release), loaded by JNA's desktop jar.
    testImplementation("org.robolectric:robolectric:4.18")
    testImplementation("androidx.compose.ui:ui-test-junit4")
    testImplementation("androidx.test:core-ktx:1.7.0")
    testImplementation("net.java.dev.jna:jna:5.19.1")
    testImplementation("androidx.work:work-testing:2.12.0")
    debugImplementation("androidx.compose.ui:ui-test-manifest")
}
