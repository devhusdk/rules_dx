# Entry naming and package-level generation

Verifies a `Main.kt` source without a `main` function stays an ordinary
library source and gets no `kotlin_binary`, and `HelperTest.kt` stays
out of the library and gets its own `kotlin_test(helper_test)` that depends on
the library.
