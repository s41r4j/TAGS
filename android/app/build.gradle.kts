import java.util.Properties

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

// Release signing comes from android/keystore.properties (never committed):
//   storeFile=/absolute/path/to/release.jks
//   storePassword=…
//   keyAlias=tags
//   keyPassword=…
val keystore = rootProject.file("keystore.properties").takeIf { it.isFile }?.let { f ->
    Properties().apply { f.inputStream().use { load(it) } }
}

android {
    namespace = "app.tags"
    compileSdk {
        version = release(37) { minorApiLevel = 2 }
    }

    defaultConfig {
        applicationId = "in.s41r4j.tags"
        minSdk = 29
        targetSdk = 36
        versionCode = 6 // First build that can import compact updates.
        versionName = "0.0.6"
        testInstrumentationRunner = "app.tags.FixtureRunner"
        // 64-bit ARM: every phone of the last several years (and the emulator on Apple
        // silicon). The models need more memory than 32-bit phones have.
        ndk { abiFilters += listOf("arm64-v8a") }
    }

    // full: everything, search by meaning included (its text model adds about 400 MB).
    // lite: without search by meaning, for phones short of space. Same app id and signature,
    // so one installs over the other.
    flavorDimensions += "size"
    productFlavors {
        create("full") {
            dimension = "size"
            isDefault = true
        }
        create("lite") {
            dimension = "size"
            versionNameSuffix = "-lite"
        }
    }

    signingConfigs {
        if (keystore != null) {
            create("release") {
                storeFile = file(keystore.getProperty("storeFile"))
                storePassword = keystore.getProperty("storePassword")
                keyAlias = keystore.getProperty("keyAlias")
                keyPassword = keystore.getProperty("keyPassword")
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            signingConfig = signingConfigs.findByName("release")
        }
        debug {
            applicationIdSuffix = ".debug"
        }
    }

    // The models are memory-mapped straight out of the APK, so they must be stored uncompressed.
    androidResources {
        noCompress += listOf("ort", "bin")
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    buildFeatures {
        compose = true
        buildConfig = true
    }

    packaging {
        resources { excludes += "/META-INF/{AL2.0,LGPL2.1}" }
        // Keep native libraries uncompressed and page-aligned (16 KB pages on Android 15+).
        jniLibs { useLegacyPackaging = false }
    }

    testOptions {
        unitTests.isReturnDefaultValues = true
    }
}

kotlin {
    compilerOptions { jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17) }
}

// The assets are built from the desktop's by ../scripts/android_assets.py.
val checkAssets by tasks.registering {
    val dir = file("src/main/assets/models")
    doLast {
        val need = listOf("vision.ort", "yunet.ort", "sface.ort", "ocr_det.ort", "ocr_rec.ort", "enhance.ort")
        val missing = need.filter { !File(dir, it).isFile }
        if (missing.isNotEmpty()) {
            throw GradleException(
                "Missing models $missing. Run ./scripts/setup.sh then python3 scripts/android_assets.py from the repository root."
            )
        }
    }
}
tasks.named("preBuild") { dependsOn(checkAssets) }

// The hidden-content detector is the desktop's Rust code (crates/tags-stego), built for the
// phone by ../scripts/android_native.sh (needs the NDK and rustup's aarch64-linux-android).
val nativeLib by tasks.registering(Exec::class) {
    val root = rootProject.projectDir.parentFile
    inputs.dir(File(root, "crates/tags-stego/src"))
    inputs.dir(file("../native/src"))
    inputs.file(file("../native/Cargo.toml"))
    outputs.file(file("src/main/jniLibs/arm64-v8a/libtags_stego.so"))
    commandLine("bash", File(root, "scripts/android_native.sh").path)
}
tasks.named("preBuild") { dependsOn(nativeLib) }

val checkMeaning by tasks.registering {
    val dir = file("src/full/assets/meaning")
    doLast {
        val missing = listOf("text.ort", "words.bin", "tokenizer.bin", "../models/cutout.ort").filter { !File(dir, it).isFile }
        if (missing.isNotEmpty()) {
            throw GradleException(
                "Missing $missing for search by meaning. Run python3 scripts/android_assets.py from the repository root, or build the lite flavor."
            )
        }
    }
}
tasks.matching { it.name.startsWith("preFull") && it.name.endsWith("Build") }.configureEach { dependsOn(checkMeaning) }

dependencies {
    val composeBom = platform("androidx.compose:compose-bom:2026.12.00")
    implementation(composeBom)
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.material:material-icons-extended:1.7.8")
    implementation("androidx.compose.ui:ui-tooling-preview")
    debugImplementation("androidx.compose.ui:ui-tooling")

    implementation("androidx.core:core-ktx:1.19.1")
    implementation("androidx.activity:activity-compose:1.13.0")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.11.1")
    implementation("androidx.lifecycle:lifecycle-viewmodel-compose:2.11.1")
    implementation("androidx.lifecycle:lifecycle-process:2.11.1")
    implementation("androidx.work:work-runtime-ktx:2.12.0")
    // Video editor: preview, effects and export (Apache 2.0).
    implementation("androidx.media3:media3-transformer:1.11.1")
    implementation("androidx.media3:media3-effect:1.11.1")
    implementation("androidx.media3:media3-exoplayer:1.11.1")
    implementation("androidx.media3:media3-ui:1.11.1")
    implementation("androidx.media3:media3-common:1.11.1")
    implementation("androidx.exifinterface:exifinterface:1.4.2")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.11.0")

    implementation("io.coil-kt.coil3:coil-compose:3.7.0")
    implementation("io.coil-kt.coil3:coil-video:3.7.0")

    implementation("com.microsoft.onnxruntime:onnxruntime-android:1.32.0")

    testImplementation("junit:junit:4.13.2")
    testImplementation("org.json:json:20250517")
}
