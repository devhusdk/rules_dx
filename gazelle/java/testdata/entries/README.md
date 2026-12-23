# Entry naming and package-level generation

Verifies a `Main.java` source without a `main` method stays an ordinary
library source and gets no `java_binary`, and `HelperTest.java` stays
out of the library and gets its own `java_test(helper_test)` that depends on
the library.
