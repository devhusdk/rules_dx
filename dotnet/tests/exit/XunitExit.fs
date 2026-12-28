module ExitTest.ExitingTests

open Xunit

[<Fact>]
let exits () : unit =
    if not (isNull (System.Environment.GetEnvironmentVariable "EXIT_EARLY")) then
        exit 0
