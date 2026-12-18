import java.util.Properties

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("com.chaquo.python")
    id("rust")
}

val tauriProperties = Properties().apply {
    val propFile = file("tauri.properties")
    if (propFile.exists()) {
        propFile.inputStream().use { load(it) }
    }
}
val androidReleaseKeystore = System.getenv("ANDROID_RELEASE_KEYSTORE")
val androidReleaseStorePassword = System.getenv("ANDROID_RELEASE_STORE_PASSWORD")
val androidReleaseKeyAlias = System.getenv("ANDROID_RELEASE_KEY_ALIAS")
val androidReleaseKeyPassword = System.getenv("ANDROID_RELEASE_KEY_PASSWORD")
val hasAndroidReleaseSigning = listOf(
    androidReleaseKeystore,
    androidReleaseStorePassword,
    androidReleaseKeyAlias,
    androidReleaseKeyPassword,
).all { !it.isNullOrBlank() }

android {
    compileSdk = 36
    namespace = "io.github.kiramei.baas_tauri"
    defaultConfig {
        manifestPlaceholders["usesCleartextTraffic"] = "false"
        applicationId = providers.gradleProperty("baasAndroidApplicationId")
            .getOrElse("io.github.kiramei.baas_tauri")
        manifestPlaceholders["baasAppLabel"] = if (applicationId == "io.github.kiramei.baas_tauri") {
            "@string/app_name"
        } else {
            "BAAS Android Dev"
        }
        minSdk = 24
        targetSdk = 36
        versionCode = tauriProperties.getProperty("tauri.android.versionCode", "1").toInt()
        versionName = tauriProperties.getProperty("tauri.android.versionName", "1.0")
        externalNativeBuild {
            cmake {}
        }
    }
    signingConfigs {
        if (hasAndroidReleaseSigning) {
            create("release") {
                storeFile = file(androidReleaseKeystore!!)
                storePassword = androidReleaseStorePassword
                keyAlias = androidReleaseKeyAlias
                keyPassword = androidReleaseKeyPassword
            }
        }
    }
    buildTypes {
        getByName("debug") {
            System.getenv("BAAS_ANDROID_DEBUG_APPLICATION_ID_SUFFIX")
                ?.takeIf { it.isNotBlank() }
                ?.let { applicationIdSuffix = it }
            manifestPlaceholders["usesCleartextTraffic"] = "true"
            isDebuggable = true
            isJniDebuggable = true
            isMinifyEnabled = false
            packaging {
                jniLibs.keepDebugSymbols.add("*/arm64-v8a/*.so")
                jniLibs.keepDebugSymbols.add("*/armeabi-v7a/*.so")
                jniLibs.keepDebugSymbols.add("*/x86/*.so")
                jniLibs.keepDebugSymbols.add("*/x86_64/*.so")
            }
        }
        getByName("release") {
            manifestPlaceholders["usesCleartextTraffic"] = "true"
            isMinifyEnabled = true
            isShrinkResources = true
            if (hasAndroidReleaseSigning) {
                signingConfig = signingConfigs.getByName("release")
            }
            packaging {
                jniLibs.useLegacyPackaging = true
            }
            proguardFiles(
                *fileTree(".") { include("**/*.pro") }
                    .plus(getDefaultProguardFile("proguard-android-optimize.txt"))
                    .toList().toTypedArray()
            )
        }
    }
    kotlinOptions {
        jvmTarget = "1.8"
    }
    buildFeatures {
        buildConfig = true
        aidl = true
    }
    externalNativeBuild {
        cmake {
            path = file("src/main/cpp/CMakeLists.txt")
            version = "3.22.1"
        }
    }
}

val clientRoot = rootProject.projectDir.resolve("../../..").canonicalFile
val runtimeRevision = clientRoot.resolve("scripts/docker/backend-runtime.rev").readText().trim()
require(runtimeRevision.matches(Regex("[0-9a-f]{40}"))) { "Invalid backend runtime revision" }
val androidRuntime = clientRoot.resolve(".cache/backend-runtime/$runtimeRevision/service/android/backend")
val pythonSources = layout.buildDirectory.dir("generated/baasPython")
val preparePythonRuntime by tasks.registering(Exec::class) {
    workingDir(clientRoot)
    commandLine("node", "scripts/backend-runtime.mjs")
}
// Preserve the Chaquopy import name used by Kotlin and legacy backends.
val stagePythonRuntime by tasks.registering(Sync::class) {
    dependsOn(preparePythonRuntime)
    from(androidRuntime) {
        into("android_backend")
    }
    into(pythonSources)
}
tasks.matching { it.name.startsWith("merge") && it.name.endsWith("PythonSources") }.configureEach {
    dependsOn(stagePythonRuntime)
}

chaquopy {
    sourceSets.getByName("main").setSrcDirs(listOf(pythonSources.get().asFile))
    defaultConfig {
        version = "3.9"
        pip {
            install("fastapi==0.95.2")
            install("uvicorn==0.22.0")
            install("websockets==15.0.1")
            install("cryptography")
            install("PyNaCl")
            install("requests")
            install("tomli")
            install("tomli-w")
            install("rich")
            install("numpy<2.0")
            install("Pillow")
        }
    }
}

rust {
    rootDirRel = "../../../"
}

dependencies {
    implementation("dev.rikka.shizuku:api:13.1.5")
    implementation("dev.rikka.shizuku:provider:13.1.5")
    implementation("androidx.webkit:webkit:1.14.0")
    implementation("androidx.appcompat:appcompat:1.7.1")
    implementation("androidx.activity:activity-ktx:1.10.1")
    implementation("androidx.lifecycle:lifecycle-process:2.10.0")
    testImplementation("junit:junit:4.13.2")
    androidTestImplementation("androidx.test.ext:junit:1.1.4")
    androidTestImplementation("androidx.test.espresso:espresso-core:3.5.0")
}

apply(from = "tauri.build.gradle.kts")
