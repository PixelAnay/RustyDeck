plugins {
    id("com.android.application")
}

android {
    namespace = "com.projectfuel.rustydeck"
    compileSdk = 36

    defaultConfig {
        applicationId = "com.projectfuel.rustydeck"
        minSdk = 21
        targetSdk = 36
        versionCode = 1
        versionName = "0.1.0"
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            signingConfig = signingConfigs.getByName("debug")
        }
    }

    // The built panel (web/apps/panel/dist) is packaged as assets.
    sourceSets["main"].assets.directories.add("../../web/apps/panel/dist")

    lint {
        abortOnError = true
        warningsAsErrors = false
    }
}

dependencies {
    implementation("androidx.webkit:webkit:1.12.1")
    implementation("com.squareup.okhttp3:okhttp:4.12.0")
    testImplementation("junit:junit:4.13.2")
}
