import java.util.Properties

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

// One version for the app and the Rust part: [workspace.package] in Cargo.toml.
var version = Regex("(?s)\\[workspace\\.package\\].*?\nversion = \"(\\d+)\\.(\\d+)\\.(\\d+)\"").find(providers.fileContents(rootProject.layout.projectDirectory.file("Cargo.toml")).asText.get())!!.groupValues.drop(1).map { it.toInt() }
// The key is kept outside the repository. Without it, release builds stay unsigned.
val signing = Properties().apply { providers.environmentVariable("ANDROID_KEYSTORE_PROPERTIES").orNull?.let { file(it) }?.takeIf { it.exists() }?.inputStream()?.use { load(it) } }
// -Pbench: installs beside the real app, for measuring without touching its login and history.
val bench = providers.gradleProperty("bench").isPresent
// With -Pbench: -PupdateFeed=http://127.0.0.1:8123/ tries an update from this computer (scripts/try-update.sh), and -PasPatch=N calls the version x.y.N.
val feed = providers.gradleProperty("updateFeed").orNull?.takeIf { bench }
providers.gradleProperty("asPatch").orNull?.takeIf { bench }?.let { version = version.take(2) + it.toInt() }

android {
    namespace = "com.ayular.lunar_light_music"
    compileSdk = 37
    defaultConfig {
        applicationId = "com.ayular.lunar_light_music"
        minSdk = 29
        targetSdk = 37
        versionCode = version[0] * 1_000_000 + version[1] * 1000 + version[2]
        versionName = version.joinToString(".")
        if (bench) applicationIdSuffix = ".kotlin"
        buildConfigField("String", "UPDATE_FEED", "\"" + (feed?.plus("latest.json") ?: if (bench) "" else "https://api.github.com/repos/AYULAR/Lunar-Light-Music-Android/releases/latest") + "\"")
        buildConfigField("String", "UPDATE_FROM", "\"" + (feed ?: "https://github.com/AYULAR/Lunar-Light-Music-Android/releases/download/") + "\"")
        manifestPlaceholders["localFeed"] = feed != null
        manifestPlaceholders["appLabel"] = if (bench) "Lunar Bench K" else "@string/app_name"
        ndk { abiFilters += "arm64-v8a" }
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
    }
    signingConfigs { if (signing.containsKey("storeFile")) create("release") {
        storeFile = file(signing.getProperty("storeFile")); storePassword = signing.getProperty("storePassword"); keyAlias = signing.getProperty("keyAlias"); keyPassword = signing.getProperty("keyPassword")
    } }
    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"))
            signingConfig = signingConfigs.findByName(if (bench) "debug" else "release")
        }
    }
    compileOptions { sourceCompatibility = JavaVersion.VERSION_17; targetCompatibility = JavaVersion.VERSION_17 }
    buildFeatures { compose = true; buildConfig = true }
    // The picture tests also run on a phone.
    sourceSets { getByName("androidTest") { kotlin.directories.add("src/test/java") } }
    androidResources { noCompress += listOf("m4a") }
    testOptions { unitTests {
        isIncludeAndroidResources = true
        all { it.systemProperty("robolectric.pixelCopyRenderMode", "hardware"); it.systemProperty("shots", providers.gradleProperty("shots").getOrElse("build/shots")); it.maxHeapSize = "1200m"; it.maxParallelForks = 2; it.testLogging { exceptionFormat = org.gradle.api.tasks.testing.logging.TestExceptionFormat.FULL; events("failed", "passed"); showStandardStreams = true } }
    } }
}

dependencies {
    implementation(platform("androidx.compose:compose-bom:2026.09.00"))
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.activity:activity-compose:1.13.1")
    implementation("androidx.core:core-ktx:1.20.0")
    implementation("androidx.media3:media3-exoplayer:1.11.2")
    implementation("androidx.profileinstaller:profileinstaller:1.4.1")
    testImplementation("androidx.test:core:1.7.0")
    testImplementation("junit:junit:4.13.2")
    testImplementation("androidx.test.ext:junit:1.3.0")
    androidTestImplementation(platform("androidx.compose:compose-bom:2026.09.00"))
    androidTestImplementation("androidx.test.ext:junit:1.3.0")
    androidTestImplementation("androidx.test:runner:1.7.0")
    androidTestImplementation("androidx.test:core:1.7.0")
    androidTestImplementation("androidx.compose.ui:ui-test-junit4")
    androidTestCompileOnly("org.robolectric:robolectric:4.18.1")
    testImplementation("org.robolectric:robolectric:4.18.1")
    testImplementation("androidx.compose.ui:ui-test-junit4")
    debugImplementation("androidx.compose.ui:ui-test-manifest")
}
