module ExitTest.ExitingTests

open NUnit.Framework

[<Test>]
let exits () : unit =
    if not (isNull (System.Environment.GetEnvironmentVariable "EXIT_EARLY")) then
        exit 0
