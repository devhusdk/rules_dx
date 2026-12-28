module ExitTest.ExitingTests

open Xunit

[<Fact>]
let exits () : unit = exit 0
