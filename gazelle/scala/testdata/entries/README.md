# Entry naming and package-level generation

Verifies a `Main.scala` source without a `main` method stays an ordinary
library source and gets no `scala_binary`, and `HelperTest.scala` is
test-owned and never enters the library.
