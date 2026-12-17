# Labely for Android

The Android shell (Phase 4, ADR-0025 to ADR-0028). The engine is Rust: `:ffi` builds it with
cargo-ndk and generates its Kotlin bindings, and `:app` is the UI.

## Requirements

- Android SDK with platform 37.2 and NDK 30.0.16248370 (`local.properties` or `ANDROID_HOME`)
- JDK 17 or newer
- `rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android`
- `cargo install cargo-ndk --locked`

## Build and test

```sh
./gradlew :app:assembleDebug                        # debug APK, all three ABIs
./gradlew :app:assembleDebug -Plabely.abis=arm64-v8a  # one ABI, faster
./gradlew :app:testDebugUnitTest                    # AppFunctions and editor logic on Robolectric, with the engine built for the host
./gradlew :app:lintDebug                            # Android Lint; the bug checks that fail it are in app/build.gradle.kts
./gradlew :ffi:connectedDebugAndroidTest            # engine smoke tests on a device or emulator
./gradlew :app:bundleRelease :app:assembleRelease   # Play bundle and APK, see docs/releasing.md
```

The Rust libraries and the Kotlin bindings are generated into `build/`. Never commit them.

The version is the workspace version of `Cargo.toml`. A release build signs with the upload key
of the `LABELY_KEYSTORE_FILE`, `LABELY_KEYSTORE_PASSWORD`, `LABELY_KEY_ALIAS` and
`LABELY_KEY_PASSWORD` variables, and is unsigned without them (ADR-0039).

## App

The screens follow `design/labely-mobile.figcraft` (ADR-0027). Debug builds list the B21 Pro
simulator under Printers, so editing and printing work without hardware. A real printer needs
Bluetooth on and the Nearby devices permission, which the app asks for on the first search.
Below Android 12 (API 26 to 30) there is no such permission: a Bluetooth scan counts as
location access there, so the app asks for the Location permission, and a search also needs
Location switched on.

A network printer (`tcp:<host>[:<port>]`) needs the local-network permission
(`ACCESS_LOCAL_NETWORK`) from Android 17 (API 37), which the app asks for before the first
connect. It is in the Nearby devices group, so Android grants it without a prompt when
Bluetooth is already allowed. AppFunctions cannot ask: they fail with a permission error until
the user has connected to the printer in the app once.

While a job prints the screen stays on, and `PrintService` (a `connectedDevice` foreground
service with a wake lock) keeps the job running when the app is in the background or the phone
is locked (ADR-0045). A network printer needs no Bluetooth permission for it. A Play release needs the foreground-service declaration for it.

Other apps can hand things to `MainActivity` (#225): a picture shared with `ACTION_SEND`
(`image/*`) starts a new label of the default size with the picture on it, and a `.labely` file
opened with `ACTION_VIEW` (type `application/x-labely`, or a path ending in `.labely`) opens as
a new label in app storage. `labely://open#…` links open as in ADR-0057. Both go through the
engine's document parser and the app's 32 MB and picture limits. A shared picture must be a
`content://` URI; a `file://` label must be a regular file outside the app's own data folder.

## AppFunctions

On Android 16 and later, assistants can create, list and print labels through the six
AppFunctions of `LabelyFunctions` (ADR-0028). Printing stays off until the user turns on
"Allow assistants to print" in Settings. On a device:

```sh
adb shell cmd app_function list-app-functions | grep org.labely.app
adb shell cmd app_function execute-app-function --package org.labely.app \
  --function 'org.labely.app.appfunctions.LabelyFunctions#createLabelFromText' \
  --parameters '{"text": "Hello"}'
```
