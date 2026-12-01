import java.io.FileInputStream
import java.util.Properties

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

val releaseKeystorePropertiesFile = rootProject.file("keystore.properties")
val releaseKeystoreProperties = Properties()
val hasReleaseKeystore = releaseKeystorePropertiesFile.exists()
if (hasReleaseKeystore) {
    releaseKeystoreProperties.load(FileInputStream(releaseKeystorePropertiesFile))
}

val repositoryRootDirectory = rootProject.file("../..")
// Resolve at build time on this host; the worktree path is the slot identity.
val devCrashlogPort = providers.exec {
    workingDir(repositoryRootDirectory)
    commandLine("node", "scripts/lib/slot.mjs", "crashlog")
}.standardOutput.asText.get().trim().toInt()
val generatedLocalizationDirectory = layout.buildDirectory.dir("generated/localization")
val generateLocalizationResources = tasks.register<Exec>("generateLocalizationResources") {
    inputs.dir(repositoryRootDirectory.resolve("languages"))
    inputs.file(repositoryRootDirectory.resolve("scripts/generate-native-language-resources.mjs"))
    outputs.dir(generatedLocalizationDirectory)
    workingDir(repositoryRootDirectory)
    commandLine("node", "scripts/generate-native-language-resources.mjs", "--android")
}

// The supporter coin is modeled once in Blender (assets/coin/build-coin.py) and
// rendered by all three shells. Staging the two files the Android renderer needs
// — the model and the prefiltered studio it reflects — rather than committing a
// second copy under app/src/main/assets keeps `assets/coin/` the only place the
// coin exists. The whole directory is NOT added as an asset source: it also holds
// the Blender script, the manifest and the iOS-only .usdz, none of which belong
// in the APK.
val generatedCoinAssetsDirectory = layout.buildDirectory.dir("generated/coin-assets")
val stageCoinAssets = tasks.register<Copy>("stageCoinAssets") {
    from(repositoryRootDirectory.resolve("assets/coin")) {
        include("futo-coin.glb")
        include("studio-env-ibl.ktx")
    }
    into(generatedCoinAssetsDirectory)
}

android {
    namespace = "com.futo.notes"
    // compileSdk 37.1 is the floor required by the androidx stack (Compose 1.13
    // needs the 37.1 minor API level; core 1.19 and lifecycle 2.11 need 37). It
    // only changes which APIs we compile against; runtime behavior follows
    // targetSdk. CI provisions the matching platforms;android-37.1 in
    // ci/android.Dockerfile. targetSdk 36 is required for Play updates from
    // 2026-08-31; targeting it accepts mandatory edge-to-edge, predictive back
    // by default, and ignored orientation/resizability restrictions on large
    // screens.
    compileSdk {
        version = release(37) { minorApiLevel = 1 }
    }

    // Pin the NDK AGP uses for native lib stripping + debug-symbol extraction
    // (the release build's debugSymbolLevel below). Without this AGP looks for
    // its default NDK, which isn't installed, and silently skips
    // stripping/extraction ("missing strip tool for ABI"). Must match the NDK
    // CI provisions for the Rust .so build (.gitlab-ci.yml: 28.2.13676358).
    // NDK r28+ links native libs 16 KB-page-aligned BY DEFAULT (Play requires
    // 16 KB page-size support for targetSdk 35+ since 2025-11-01) — r27 needed
    // explicit -Wl,-z,max-page-size=16384 flags, r28 removes that need.
    // NOTE: do not also set ndk.dir in local.properties — a version mismatch
    // between the two breaks NDK resolution and re-triggers the skip.
    ndkVersion = "28.2.13676358"

    defaultConfig {
        applicationId = "com.futo.notes"
        // Android 9 is the minimum supported OS version.
        minSdk = 28
        targetSdk = 36
        versionCode = (System.getenv("VERSION_CODE") ?: "1").toInt()
        versionName = System.getenv("VERSION_NAME") ?: "0.1.0"
        manifestPlaceholders["appLabel"] = "@string/app_name"
        // Hosted sign-in redirect scheme (ADR 0014); debug overrides both. Not
        // BuildConfig.DEBUG: the perf variant is a non-debuggable dev build.
        manifestPlaceholders["hostedRedirectScheme"] = "tech.futo.notes"
        buildConfigField("boolean", "HOSTED_DEV_REDIRECT", "false")
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        buildConfigField("int", "DEV_CRASHLOG_PORT", devCrashlogPort.toString())
    }

    // ── Distribution flavors ────────────────────────────────────────────────
    // Where the build is DISTRIBUTED, and nothing else:
    //
    //   direct — GitLab releases, Obtainium, F-Droid. Ships the universal APK
    //            (`:app:assembleDirectRelease`). The dev-loop default, so a
    //            bare `just android-native` builds what most users install.
    //   play   — Google Play only. Ships the AAB (`:app:bundlePlayRelease`);
    //            publish:android uploads that and nothing else.
    //
    // CRITICAL: neither flavor sets an applicationIdSuffix, and both use the
    // same signingConfig. Both are `com.futo.notes` (`.dev` on debug), so a
    // Play install and a direct APK are literally the same app — a user can
    // replace one with the other and keep their notes and preferences. A
    // flavor that added a suffix would strand them with a second, empty
    // install; DistributionFlavorTest locks that against both flavors.
    //
    // BuildConfig.IS_PLAY_BUILD is the seam for Play-only behavior; nothing
    // reads it yet. Per-flavor constants belong HERE, as buildConfigField
    // entries on the two flavors below (LICENSE_DISTRIBUTION is the first one); a
    // `if (BuildConfig.IS_PLAY_BUILD)` branch in shared Kotlin is the
    // second choice, and a flavor-specific source set (app/src/play,
    // app/src/direct) the third — each of those needs both flavors compiled,
    // which CI and `just build-android-native` do.
    //
    // LICENSE_DISTRIBUTION says where the build is installed from, and nothing
    // more: Rust's licensePurchaseSurface decides what that means (direct links
    // out to checkout; play names the website without a link,
    // docs/spec/license.md § Store posture) and licenseSurfaceRowActions owns
    // the resulting controls. This is a build constant, never a user preference.
    flavorDimensions += "distribution"
    productFlavors {
        create("direct") {
            dimension = "distribution"
            buildConfigField("boolean", "IS_PLAY_BUILD", "false")
            buildConfigField(
                "uniffi.futo_notes_ffi.LicenseDistribution",
                "LICENSE_DISTRIBUTION",
                "uniffi.futo_notes_ffi.LicenseDistribution.ANDROID_DIRECT",
            )
        }
        create("play") {
            dimension = "distribution"
            buildConfigField("boolean", "IS_PLAY_BUILD", "true")
            buildConfigField(
                "uniffi.futo_notes_ffi.LicenseDistribution",
                "LICENSE_DISTRIBUTION",
                "uniffi.futo_notes_ffi.LicenseDistribution.ANDROID_PLAY",
            )
        }
    }

    signingConfigs {
        if (hasReleaseKeystore) {
            create("release") {
                keyAlias = releaseKeystoreProperties["keyAlias"] as String
                keyPassword = releaseKeystoreProperties["password"] as String
                storeFile = file(releaseKeystoreProperties["storeFile"] as String)
                storePassword = releaseKeystoreProperties["password"] as String
            }
        }
    }

    buildTypes {
        debug {
            applicationIdSuffix = ".dev"
            // `just test-android-keystroke-latency`: a separate, non-debuggable dev app.
            if (project.findProperty("futoEditorPerf") == "true") {
                applicationIdSuffix = ".perf.dev"
                isDebuggable = false
            }
            if (project.findProperty("futoDebuggable") == "false") isDebuggable = false
            manifestPlaceholders["appLabel"] = "@string/app_name_debug"
            manifestPlaceholders["hostedRedirectScheme"] = "tech.futo.notes.dev"
            buildConfigField("boolean", "HOSTED_DEV_REDIRECT", "true")
            // Hosted sync ("Log in with FUTO") is always compiled into a debug
            // build — this is the dogfooding surface (ADR 0003 decision 13).
            buildConfigField("boolean", "HOSTED_SYNC", "true")
        }

        release {
            // Hosted sync in a RELEASE build is opt-in, and the default is off,
            // because this build type is what reaches the store. CI turns it on
            // for the internal track only (see .gitlab-ci.yml build:android-native:
            // a prerelease tag is the internal build; a stable vX.Y.Z tag is the
            // store build and never sets this). Locally:
            //   FUTO_HOSTED_SYNC=true ./gradlew :app:assembleRelease
            buildConfigField(
                "boolean",
                "HOSTED_SYNC",
                if (System.getenv("FUTO_HOSTED_SYNC") == "true") "true" else "false",
            )
            if (hasReleaseKeystore) {
                signingConfig = signingConfigs.getByName("release")
            }
            // Ship every ABI we build a .so for. x86_64 is NOT just an
            // emulator concern: de-Googled installs (ChromeOS/ARC, Waydroid,
            // Windows Subsystem for Android, x86 tablets) are common in our
            // audience, and omitting x86_64 left those devices with no matching
            // native lib — an UnsatisfiedLinkError on the universal APK, or a
            // missing-ABI-split on the Play/Aurora path. armv7 stays for older
            // 32-bit devices. Combined with the non-splitting `bundle` block
            // below, the base APK carries all three ABIs.
            ndk {
                abiFilters += listOf("arm64-v8a", "armeabi-v7a", "x86_64")
                // Extract native debug symbols from libfuto_notes_ffi.so into a
                // native-debug-symbols file inside the AAB so Play can
                // symbolicate native crashes/ANRs. SYMBOL_TABLE captures every
                // function name and is tied to what the Rust release-ffi lib
                // reliably carries: the symbol table kept by strip = "none"
                // (the Rust code emits no DWARF, so "FULL" would add only
                // incidental line info from C deps). AGP strips the symbol
                // table from the .so delivered to devices (~16MB → ~9.5MB);
                // the symbols travel to Play only. Requires ndkVersion above.
                debugSymbolLevel = "SYMBOL_TABLE"
            }
        }
    }

    // Play distribution = Android App Bundle of the `play` flavor
    // (`./gradlew :app:bundlePlayRelease`).
    // Config splits are turned OFF: with splitting on, AGP marks the base APK
    // `isSplitRequired="true"`, and any device that launches without the full
    // split set gets the OS "missing splits" recovery dialog ("Something went
    // wrong. Check that Google Play is enabled…" — that string is baked into
    // the platform, so it shows even on de-Googled devices with no Play).
    // Aurora Store reconstructs the split set from our Play AAB on de-Googled
    // devices and frequently lands an incomplete set, triggering exactly that
    // dialog. Disabling the splits makes the bundle deliver ONE self-contained
    // APK (all ABIs/densities/languages in the base), so the install can never
    // be missing a required split. Play still accepts a non-splitting AAB; the
    // only cost is a larger per-device download, which is negligible here and
    // worth it for de-Googled compatibility. This makes the Play/Aurora install
    // match the self-contained universal APK we ship via GitLab/Obtainium.
    bundle {
        abi { enableSplit = false }
        density { enableSplit = false }
        language { enableSplit = false }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    buildFeatures {
        compose = true
        buildConfig = true
    }
    // AGP 9's source-set DSL takes plain paths, not Providers, so the generated
    // directories are resolved here; the preBuild dependsOn below is what makes
    // the merge wait for the tasks that fill them.
    sourceSets {
        getByName("main") {
            val localization = generatedLocalizationDirectory.get().asFile
            res.directories += localization.resolve("res").path
            kotlin.directories += localization.resolve("kotlin").path
            assets.directories += generatedCoinAssetsDirectory.get().asFile.path
        }
        getByName("androidTest") {
            assets.directories += repositoryRootDirectory.resolve("tests/localization").path
            assets.directories += repositoryRootDirectory.resolve("tests/conformance").path
        }
    }
    // libfuto_notes_ffi.so per-ABI is staged by scripts/build-rust-android.sh.
    // Retired generated editor bundles in warm checkouts are never packaged.
    androidResources { ignoreAssetsPattern += ":editor.html" }
}

tasks.named("preBuild").configure {
    dependsOn(generateLocalizationResources)
    // Registering the directory as an asset source does NOT make the merge wait
    // for the task that fills it: the first build after a clean packaged an APK
    // with no coin in it and failed silently to the flat glyph at runtime.
    dependsOn(stageCoinAssets)
}

// A release must ship libfuto_notes_ffi.so for every ABI in abiFilters, but the
// dev recipes build only the connected device's (ABIS=device in
// scripts/build-rust-android.sh). A bare `./gradlew …Release` after one would
// package a single ABI and die with UnsatisfiedLinkError everywhere else.
val jniLibsDirectory = file("src/main/jniLibs")
tasks.configureEach {
    if (!name.matches(Regex("merge\\w+ReleaseJniLibFolders"))) return@configureEach
    val shippedAbis = android.buildTypes.getByName("release").ndk.abiFilters.toList()
    doFirst {
        val missingAbis = shippedAbis.filterNot {
            jniLibsDirectory.resolve("$it/libfuto_notes_ffi.so").isFile
        }
        check(missingAbis.isEmpty()) {
            "No libfuto_notes_ffi.so for $missingAbis — run `just build-rust-android` " +
                "with ABIS unset (every shipped ABI) before a release build."
        }
    }
}

// Lockfile + vulnerability pins for what ships. Kept out of app/: AGP's release
// lint parses every *.gradle.kts in the module directory and crashes on this one.
apply(from = rootProject.file("gradle/dependency-pins.gradle.kts"))

dependencies {
    // Keep the BOM on the Compose train that activity-compose pulls in
    // transitively, so material3/foundation/ui stay consistent (a stale BOM
    // once left material3 on 1.3.x against foundation 1.9.2 — skew).
    val composeBom = platform("androidx.compose:compose-bom:2026.11.01")
    implementation(composeBom)
    // enableEdgeToEdge() only stops calling the deprecated
    // Window.setStatusBarColor/setNavigationBarColor internally on API 35 as of
    // androidx.activity 1.12.0 (it draws bar scrims via a ProtectionLayout overlay
    // instead). Below 1.12 the Play "deprecated edge-to-edge APIs" warning fires
    // even through enableEdgeToEdge(), so 1.12.0 is the floor.
    implementation("androidx.activity:activity-compose:1.13.0")
    // FileProvider (camera capture staging for the editor image picker).
    implementation("androidx.core:core-ktx:1.19.1")
    // Chrome Custom Tabs: the hosted sign-in / checkout / customer-portal
    // surface (ADR 0003 decision 1). A tab keeps the browser's own cookies, so
    // an existing FUTO session makes a second sign-in one tap — which is
    // exactly what an embedded WebView cannot do.
    implementation("androidx.browser:browser:1.10.0")
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.material3:material3")
    // View-based Material Components: supplies the app's manifest theme
    // (Theme.Material3.DayNight.NoActionBar) used as the Activity window theme.
    implementation("com.google.android.material:material:1.14.0")
    implementation("androidx.compose.material:material-icons-extended")
    implementation("androidx.lifecycle:lifecycle-runtime-ktx:2.11.1")
    // LocalLifecycleOwner: the hosted wizard watches pause/resume to notice the
    // person coming back from a Custom Tab (which has no dismissal callback).
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.11.1")

    // Pairing's camera (ADR 0003 decision 5): CameraX for the preview and the
    // frame stream, ZXing for both halves of the QR code — drawing the one this
    // device shows, and reading the one it points at.
    //
    // ZXing rather than ML Kit deliberately. ML Kit's barcode scanning reaches
    // Google Play services (the unbundled artifact requires it outright; even
    // the bundled one pulls play-services-basement in), and this app ships on
    // F-Droid and to de-Googled devices — the same audience the missing-splits
    // work was for. A scanner that quietly does nothing there would fail
    // exactly the people this repo cares most about. ZXing core is plain Java
    // with no Google dependency at all, so the scanner behaves identically on a
    // device with no Play services.
    implementation("androidx.camera:camera-core:1.7.0")
    implementation("androidx.camera:camera-camera2:1.7.0")
    implementation("androidx.camera:camera-lifecycle:1.7.0")
    implementation("androidx.camera:camera-view:1.7.0")
    implementation("com.google.zxing:core:3.5.4")

    // UniFFI-generated Kotlin bindings use JNA to call libfuto_notes_ffi.so.
    // 5.17.0: first version whose bundled libjnidispatch.so is 16 KB-page-aligned
    // (the fix landed across 5.16.0 + 5.17.0; 5.16.0 alone was incomplete), so it
    // is the floor. 5.14.0 SIGSEGVs on 16 KB-page devices — part of the Play 16 KB
    // block. Re-check libjnidispatch.so's LOAD alignment on every bump.
    implementation("net.java.dev.jna:jna:5.19.1@aar")

    // Remote (HTTP/HTTPS) images in the native editor: Coil fetches and decodes
    // over OkHttp with platform TLS. The loader disables Coil's disk cache.
    implementation("io.coil-kt.coil3:coil:3.6.3")
    implementation("io.coil-kt.coil3:coil-network-okhttp:3.6.3")

    // Coroutines for the async SyncClient FFI methods.
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.11.0")

    // Filament draws the supporter coin (com.futo.notes.ui.SupporterCoin). It is
    // the only 3D content in the app, and the reason it is worth an engine is
    // that the coin is gold: metal is defined by what it reflects, and a shape
    // with a gradient painted on it reads as a sticker however correctly it is
    // projected. gltfio loads assets/coin/futo-coin.glb; filament-utils supplies
    // KTX1Loader for the prefiltered environment.
    //
    // The version MUST match scripts/coin-ibl-pin.json: cmgen from a different
    // Filament release can write a cubemap this runtime reads as the wrong
    // lighting rather than rejecting.
    implementation("com.google.android.filament:filament-android:1.71.5")
    implementation("com.google.android.filament:gltfio-android:1.71.5")
    implementation("com.google.android.filament:filament-utils-android:1.71.5")

    debugImplementation("androidx.compose.ui:ui-test-manifest")

    // JVM unit tests (pure logic only — e.g. SyncManager's seed-URL selection).
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.json:json:20260814")
    // A test Main dispatcher for SyncManager's lifecycle races; same version as
    // kotlinx-coroutines-android above.
    testImplementation("org.jetbrains.kotlinx:kotlinx-coroutines-test:1.11.0")

    androidTestImplementation(composeBom)
    androidTestImplementation("androidx.compose.ui:ui-test-junit4")
    androidTestImplementation("androidx.test.ext:junit:1.3.0")
    androidTestImplementation("androidx.test:runner:1.7.0")
}

apply(from = "performance.gradle")
apply(from = "store-billing.gradle")
apply(from = "device-test-abis.gradle")
