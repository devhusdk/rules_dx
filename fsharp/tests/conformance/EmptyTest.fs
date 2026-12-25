module Conformance.EmptyTest

open Xunit.Runner.InProc.SystemConsole

[<EntryPoint>]
let main args =
    ConsoleRunner.Run(args).GetAwaiter().GetResult()
