import java.util.Properties

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

val repoRoot = rootProject.projectDir.parentFile
val sdkDir: String = Properties().run {
    val f = rootProject.file("local.properties")
    if (f.exists()) f.inputStream().use { load(it) }
    getProperty("sdk.dir") ?: System.getenv("ANDROID_HOME") ?: ""
}
val cargo: String = File(System.getProperty("user.home"), ".cargo/bin/cargo.exe").takeIf { it.exists() }?.path ?: "cargo"
val jniDir = layout.projectDirectory.dir("src/main/jniLibs")
val bindingsDir: File = layout.buildDirectory.dir("generated/uniffi").get().asFile

// The Rust core (crates/stm-ffi) for the phone (arm64) and the emulator (x86_64).
val cargoBuild = tasks.register<Exec>("cargoBuild") {
    group = "rust"
    workingDir = repoRoot
    environment("ANDROID_HOME", sdkDir)
    // Resolving the NDK directory installs the NDK version below if it is missing.
    val ndk = androidComponents.sdkComponents.ndkDirectory
    doFirst { environment("ANDROID_NDK_HOME", ndk.get().asFile.path) }
    commandLine(cargo, "ndk", "-t", "arm64-v8a", "-t", "x86_64", "-P", "28", "-o", jniDir.asFile.path,
        "build", "--profile", "android", "-p", "stm-ffi")
}

// The Kotlin side of the bindings, read from the library itself.
val uniffiBindgen = tasks.register<Exec>("uniffiBindgen") {
    group = "rust"
    dependsOn(cargoBuild)
    workingDir = repoRoot
    commandLine(cargo, "run", "-q", "-p", "stm-ffi", "--features", "bindgen", "--bin", "uniffi-bindgen", "--",
        "generate", "--library", jniDir.file("arm64-v8a/libstm_ffi.so").asFile.path,
        "--language", "kotlin", "--no-format", "--out-dir", bindingsDir.path)
}

tasks.named("preBuild") { dependsOn(uniffiBindgen) }

android {
    namespace = "com.speakingtome.keyboard"
    compileSdk = 37
    ndkVersion = "30.0.16248370"

    defaultConfig {
        applicationId = "com.speakingtome.keyboard"
        minSdk = 28
        targetSdk = 37
        versionCode = 33
        versionName = "0.15.0"
        // The key of KLIPY (GIFs) for the whole app: KLIPY_KEY in ~/.gradle/gradle.properties,
        // never in the repository. Without it, the app has no GIFs.
        val klipy = providers.gradleProperty("KLIPY_KEY").orNull.orEmpty().trim()
        require(klipy.all { it.isLetterOrDigit() || it in "-_." }) { "KLIPY_KEY: unexpected character" }
        buildConfigField("String", "KLIPY_KEY", "\"$klipy\"")
    }

    // The publishing key and its password live outside the repository, in
    // ~/.gradle/gradle.properties (STM_KEYSTORE, STM_KEYSTORE_PASSWORD, STM_KEY_ALIAS).
    val keystore = providers.gradleProperty("STM_KEYSTORE").orNull
    signingConfigs {
        if (keystore != null) create("release") {
            storeFile = file(keystore)
            storePassword = providers.gradleProperty("STM_KEYSTORE_PASSWORD").get()
            keyAlias = providers.gradleProperty("STM_KEY_ALIAS").get()
            keyPassword = providers.gradleProperty("STM_KEYSTORE_PASSWORD").get()
        }
    }

    buildFeatures { buildConfig = true }

    buildTypes {
        release {
            isMinifyEnabled = false
            signingConfig = signingConfigs.findByName("release")
        }
    }

    sourceSets["main"].java.srcDir(bindingsDir)

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

kotlin {
    compilerOptions {
        jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17)
    }
}

dependencies {
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.json:json:20240303")
    implementation("androidx.core:core-ktx:1.16.0")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.9.0")
    // UniFFI's Kotlin bindings call the Rust library through JNA.
    implementation("net.java.dev.jna:jna:5.17.0@aar")
    // Sign-in to Google Drive, for the sync with the Windows app.
    implementation("com.google.android.gms:play-services-auth:21.3.0")
}
