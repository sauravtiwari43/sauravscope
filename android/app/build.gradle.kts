import java.util.Properties

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

// Optional: a file with file, password and alias of your release key. It can live
// anywhere; name it with -PsigningFile=<path>.
val signingFile = providers.gradleProperty("signingFile").getOrElse("keystore.properties")
val releaseKey = Properties().apply {
    rootProject.file(signingFile).takeIf { it.exists() }?.inputStream()?.use(::load)
}

android {
    namespace = "com.sauravtiwari.sauravscope"
    compileSdk { version = release(37) }
    defaultConfig {
        applicationId = "com.sauravtiwari.sauravscope"
        minSdk = 26
        targetSdk = 36
        // Tests of the update button pretend to be an older version.
        versionCode = providers.gradleProperty("testCode").getOrElse("3").toInt()
        versionName = providers.gradleProperty("testVersion").getOrElse("0.3.0")
    }
    signingConfigs {
        if (!releaseKey.isEmpty) create("release") {
            storeFile = rootProject.file(releaseKey.getProperty("file"))
            storePassword = releaseKey.getProperty("password")
            keyPassword = releaseKey.getProperty("password")
            keyAlias = releaseKey.getProperty("alias")
        }
    }
    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"))
            // Without a release key, this computer's debug key makes it installable.
            signingConfig = signingConfigs.findByName("release") ?: signingConfigs.getByName("debug")
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_11
        targetCompatibility = JavaVersion.VERSION_11
    }
    // The fonts the desktop app uses too, with their licences.
    sourceSets["main"].assets.srcDir("../../assets/fonts")
    buildFeatures {
        compose = true
        buildConfig = true
    }
}

dependencies {
    implementation(platform("androidx.compose:compose-bom:2025.12.00"))
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.compose.ui:ui")
    implementation("androidx.activity:activity-compose:1.9.1")
    testImplementation("junit:junit:4.13.2")
}
