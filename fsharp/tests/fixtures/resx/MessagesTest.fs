module MessagesTests

open Xunit

[<Fact>]
let ``A resx file is read at run time`` () =
    Assert.Equal("hello from a resource", Messages.hello ())
