"""The provider by which the JVM quality aspects know the Android SDK among the dependencies of a target."""

visibility(["//android/private/library", "//java/private/quality"])

JvmAndroidSdkInfo = provider(
    doc = "Android platform jars that a dependency of an Android JVM target provides.",
    fields = {"jars": "depset[File]: the android.jar of the resolved Android SDK"},
)
