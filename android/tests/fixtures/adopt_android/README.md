# Adopt Android example

A Gradle-shaped tree with a Rust core, a C++ summary, a Java bridge and an APK.
It has no Gradle files. The Rust, C++ and Java targets build and test on any
host.

| Package  | Role                                                                                                               |
| -------- | ------------------------------------------------------------------------------------------------------------------ |
| `native` | `core` Rust static library (word count, Adler-32), `summary` C++ library, `jni_bridge` JNI entry point for Android |
| `app`    | `report` Java library, `adopt_apk` APK with its own manifest, Java activity, resource and asset                    |

The APK builds with the pinned Android SDK, so you need no `ANDROID_HOME`:

```sh
bazel build //android/tests/fixtures/adopt_android/...
bazel test //android/tests/fixtures/adopt_android/...
```

`check_apk_test` checks the unsigned APK on Linux x86_64. `inspect_apk_test`
checks the badging, the dex classes, the asset, the JNI symbol in
`libadopt_apk_bin.so` for both ABIs and the debug signature.

With an emulator on `emulator-5554`, install and start the app and read its log:

```sh
bazel run //android/tests/fixtures/adopt_android/app:install
bazel run //android/tests/fixtures/adopt_android/app:start
bazel run //android/tests/fixtures/adopt_android/app:log
```

`log` shows the activity output under the `DxAdoptAndroid` tag:

```text
native=words=3 adler32=...
resource=Adopt Android
asset=hello adopt android
bridge=jni
```

To set up your own repo, see [Setup](../../../README.md#setup). The app ID,
manifest, API level, permissions and ABIs belong to your app.
