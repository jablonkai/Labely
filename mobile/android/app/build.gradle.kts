import groovy.json.JsonSlurper
import javax.inject.Inject

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
    alias(libs.plugins.ksp)
}

val repoRoot: File = rootDir.resolve("../..").canonicalFile
val cargoBin: String =
    providers.environmentVariable("CARGO").orNull
        ?: File(System.getProperty("user.home"), ".cargo/bin/cargo").takeIf(File::exists)?.path
        ?: "cargo"

// The version is the workspace version of Cargo.toml (ADR-0039).
val labelyVersion: String =
    Regex("""(?m)^version\s*=\s*"([^"]+)"""")
        .find(providers.fileContents(layout.projectDirectory.file("../../../Cargo.toml")).asText.get())
        ?.groupValues
        ?.get(1)
        ?: error("Cargo.toml has no workspace version")

// Play wants a version code that grows: 1.2.3 is 100200399 and 1.2.3-rc.4 is 100200304, so a
// pre-release sorts before its release and each one has its own code. Only `rc.N` is a
// pre-release: any other suffix would share a code with it, so it fails the build.
// `labely.versionCode` overrides it, for a second upload of the same version.
val labelyVersionCode: Int =
    providers.gradleProperty("labely.versionCode").orNull?.toInt()
        ?: run {
            val parts =
                Regex("""(\d+)\.(\d+)\.(\d+)(?:-rc\.(\d+))?""").matchEntire(labelyVersion)?.groupValues
                    ?: error(
                        "Unsupported version \"$labelyVersion\" in Cargo.toml: the Android version code takes " +
                            "X.Y.Z or X.Y.Z-rc.N (such as 1.2.3 or 1.2.3-rc.4)",
                    )
            val (major, minor, patch) = parts.drop(1).take(3).map(String::toInt)
            // The number of the release candidate; 99 is the release itself. A candidate above 98
            // has no code of its own left, so it fails the build like an unsupported suffix.
            val stage =
                if (parts[4].isEmpty()) {
                    99
                } else {
                    parts[4].toIntOrNull()?.takeIf { it in 0..98 }
                        ?: error(
                            "Unsupported version \"$labelyVersion\" in Cargo.toml: the Android version code takes " +
                                "release candidates rc.0 to rc.98 only. Use a new X.Y.Z, or pass " +
                                "-Plabely.versionCode=<code> to set the version code yourself",
                        )
                }
            (major * 1_000_000 + minor * 1_000 + patch) * 100 + stage
        }

// The upload key of a release build. Without the four variables the release is not signed.
val keystoreFile: String? = providers.environmentVariable("LABELY_KEYSTORE_FILE").orNull?.takeIf(String::isNotEmpty)

android {
    namespace = "org.labely.app"
    compileSdk {
        version = release(37) { minorApiLevel = 2 }
    }

    defaultConfig {
        applicationId = "org.labely.app"
        minSdk { version = release(26) }
        targetSdk { version = release(37) }
        versionCode = labelyVersionCode
        versionName = labelyVersion
        // Only the ABIs the engine is built for; JNA alone would add mips, armeabi and x86.
        ndk {
            abiFilters +=
                providers.gradleProperty("labely.abis").get().split(",").map(String::trim).filter(String::isNotEmpty)
        }
    }

    signingConfigs {
        if (keystoreFile != null) {
            create("upload") {
                storeFile = file(keystoreFile)
                storePassword = providers.environmentVariable("LABELY_KEYSTORE_PASSWORD").get()
                keyAlias = providers.environmentVariable("LABELY_KEY_ALIAS").get()
                keyPassword = providers.environmentVariable("LABELY_KEY_PASSWORD").get()
            }
        }
    }

    buildTypes {
        release {
            signingConfig = signingConfigs.findByName("upload")
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"))
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    buildFeatures {
        compose = true
    }

    // Per-app language (Settings → Language) from res/values-* (ADR-0027).
    androidResources {
        generateLocaleConfig = true
    }

    // The in-app language picker (AppLanguage) needs every language in the install, so the
    // Play bundle does not split by language.
    bundle {
        language {
            enableSplit = false
        }
    }

    // Robolectric reads the merged manifest and resources (AppFunctions tests, ADR-0028).
    testOptions {
        unitTests.isIncludeAndroidResources = true
    }

    // Warnings that point at a bug, not at style, fail `lintRelease` like the default errors do
    // (#291). detekt has no stable release for this Kotlin version. Suppress a false positive at
    // its place, with the reason.
    lint {
        error +=
            setOf(
                // Leaks and lifecycle
                "HandlerLeak", "ImplicitSamInstance", "Recycle", "StaticFieldLeak", "UnclosedTrace",
                "Wakelock", "WakelockTimeout", "WifiManagerPotentialLeak",
                // Results and errors that get lost
                "AssertionSideEffect", "CheckResult", "CommitPrefEdits", "DefaultUncaughtExceptionDelegation",
                "MutatingSharedPrefs", "NoOp",
                // Logic slips
                "BrokenIterator", "BuildListAdds", "DefaultLocale", "ShiftFlags", "SimpleDateFormat",
                // Files and intents of other apps
                "IntentReset", "MissingExplicitUriGrant", "UnsafeIntentLaunch",
                "UnsanitizedFilenameFromContentProvider",
                // Compose: effects, state and pointer input
                "ContextCastToActivity", "LocalContextConfigurationRead", "LocalContextGetResourceValueCall",
                "LocalContextResourcesRead", "MultipleAwaitPointerEventScopes", "MutableCollectionMutableState",
                "OpaqueUnitKey", "ReturnFromAwaitPointerEventScope", "SuspiciousCompositionLocalModifierRead",
                "SuspiciousModifierThen",
            )
    }
}

// An unchecked cast fails later and elsewhere, so it does not compile (#291).
kotlin {
    compilerOptions {
        freeCompilerArgs.add("-Xwarning-level=UNCHECKED_CAST:error")
    }
}

/** Builds the engine for the host, so Robolectric tests run the real engine through JNA (ADR-0028). */
abstract class CargoHostTask @Inject constructor(private val exec: ExecOperations) : DefaultTask() {
    @get:Input abstract val cargo: Property<String>
    @get:Internal abstract val workspace: DirectoryProperty

    @TaskAction
    fun build() {
        exec.exec {
            workingDir = workspace.get().asFile
            commandLine(cargo.get(), "build", "-p", "labely-ffi", "--lib")
        }
    }
}

val cargoHost =
    tasks.register<CargoHostTask>("cargoHost") {
        group = "rust"
        description = "Builds the Labely engine for the host, for unit tests."
        cargo = cargoBin
        workspace = layout.dir(provider { repoRoot })
        // cargo decides what is up to date.
        outputs.upToDateWhen { false }
    }

/** Points JNA at the engine `cargoHost` built, in cargo's target directory (#352). */
class JnaLibraryPath(@get:Input val dir: Provider<String>) : CommandLineArgumentProvider {
    override fun asArguments() = listOf("-Djna.library.path=${dir.get()}")
}

// CARGO_TARGET_DIR or a cargo config can move the target directory, so ask cargo for it.
val hostLibDir: Provider<String> =
    providers
        .exec {
            workingDir = repoRoot
            commandLine(cargoBin, "metadata", "--format-version", "1", "--no-deps")
        }.standardOutput.asText
        .map { json ->
            val target = (JsonSlurper().parseText(json) as Map<*, *>)["target_directory"] as String
            File(target, "debug").path
        }

tasks.withType<Test>().configureEach {
    dependsOn(cargoHost)
    // Robolectric and the engine's rasters do not fit in the 512 MB default.
    maxHeapSize = "2g"
    jvmArgumentProviders.add(JnaLibraryPath(hostLibDir))
}

dependencies {
    implementation(project(":ffi"))
    implementation(platform(libs.compose.bom))
    implementation(libs.compose.ui)
    implementation(libs.compose.material3)
    implementation(libs.compose.ui.tooling.preview)
    implementation(libs.activity.compose)
    debugImplementation(libs.compose.ui.tooling)

    // AppFunctions (ADR-0011, ADR-0028).
    implementation(libs.appfunctions)
    ksp(libs.appfunctions.compiler)

    // Camera barcode and QR scanning, on the device (#41).
    implementation(libs.camera.camera2)
    implementation(libs.camera.lifecycle)
    implementation(libs.camera.view)
    implementation(libs.zxing.cpp)

    testImplementation(libs.junit)
    testImplementation(libs.robolectric)
    testImplementation(libs.androidx.test.core)
    testImplementation(libs.appfunctions.testing)
    // The desktop JNA jar carries the host's jnidispatch; the app's JNA is the Android aar.
    testImplementation(libs.jna)
}
