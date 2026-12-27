import java.util.Properties

plugins { id("com.android.application") version "9.5.3" }

android {
    namespace = "dev.clipsync"
    compileSdk = 37
    defaultConfig {
        applicationId = "dev.clipsync"
        minSdk = 29
        // Keep at 36. From 37, Android 17 withholds SMS codes from the app for three hours.
        targetSdk = 36
        versionCode = 1
        versionName = "0.1.0"
    }
    // Also used for debug builds: the FUTO keyboard hand-off needs matching signatures.
    val keys = rootProject.file("keystore.properties")
    if (keys.exists()) {
        val p = Properties().apply { keys.inputStream().use(::load) }
        val own = signingConfigs.create("own") {
            storeFile = file(p.getProperty("storeFile"))
            storePassword = p.getProperty("storePassword")
            keyAlias = p.getProperty("keyAlias")
            keyPassword = p.getProperty("keyPassword")
        }
        buildTypes.all { signingConfig = own }
    }
    buildFeatures { aidl = true }
    lint { disable += "OldTargetApi" }
}

dependencies {
    implementation("dev.rikka.shizuku:api:13.1.5")
    implementation("dev.rikka.shizuku:provider:13.1.5")
    implementation("com.squareup.okhttp3:okhttp:5.5.1")
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.json:json:20250517")
}
