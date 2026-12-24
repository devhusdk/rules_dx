# Entry naming and package-level generation

Verifies a `Main.fs` source without an `EntryPoint` stays an ordinary
library source and gets no `fsharp_binary`, and `HelperTest.fs` is
test-owned and never enters the library.
