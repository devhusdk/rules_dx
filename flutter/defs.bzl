"""Public Flutter API."""

load(
    "//flutter/private:defs.bzl",
    _flutter_android_app = "flutter_android_app",
    _flutter_app = "flutter_app",
    _flutter_bench = "flutter_bench",
    _flutter_font = "flutter_font",
    _flutter_font_family = "flutter_font_family",
    _flutter_gen_l10n = "flutter_gen_l10n",
    _flutter_ios_app = "flutter_ios_app",
    _flutter_library = "flutter_library",
    _flutter_test = "flutter_test",
    _flutter_web_app = "flutter_web_app",
    _flutter_web_bundle = "flutter_web_bundle",
)

flutter_android_app = _flutter_android_app
flutter_app = _flutter_app
flutter_bench = _flutter_bench
flutter_font = _flutter_font
flutter_font_family = _flutter_font_family
flutter_gen_l10n = _flutter_gen_l10n
flutter_ios_app = _flutter_ios_app
flutter_library = _flutter_library
flutter_test = _flutter_test
flutter_web_app = _flutter_web_app
flutter_web_bundle = _flutter_web_bundle
