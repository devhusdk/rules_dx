module GreeterTests

open Xunit

[<Fact>]
let ``Greet returns hello world`` () =
    Assert.Equal("hello world", Greeter.greet "world")

[<Theory>]
[<InlineData("world", "hello world")>]
[<InlineData("xunit", "hello xunit")>]
let ``Greet greets by name`` (name: string, expected: string) =
    Assert.Equal(expected, Greeter.greet name)
