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

    // The built panel (web/apps/panel/dist) is copied into assets/panel by the copyPanel task.
    sourceSets["main"].assets.directories.add(layout.buildDirectory.dir("panel-assets").get().asFile.path)

    lint {
        abortOnError = true
        warningsAsErrors = false
        fatal += "NewApi"
    }
}

val copyPanel by tasks.registering(Sync::class) {
    val dist = file("../../web/apps/panel/dist")
    from(dist)
    into(layout.buildDirectory.dir("panel-assets/panel"))
    doFirst {
        if (!dist.resolve("index.html").exists()) {
            logger.warn("web/apps/panel/dist is missing: the APK will have no panel. Run `pnpm --filter panel build` in web/.")
        }
    }
}
tasks.matching { it.name == "preBuild" }.configureEach { dependsOn(copyPanel) }

dependencies {
    implementation("androidx.webkit:webkit:1.12.1")
    implementation("com.squareup.okhttp3:okhttp:4.12.0")
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.json:json:20240303")
}

