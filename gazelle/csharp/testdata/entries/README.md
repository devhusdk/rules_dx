# Entry naming and package-level generation

Verifies a `Main.cs` source without a `Main` method stays an ordinary
library source and gets no `csharp_binary`, and `HelperTest.cs` is
test-owned and never enters the library.
