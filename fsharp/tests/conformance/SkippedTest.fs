module Conformance.SkippedTest

open Xunit
open Xunit.Runner.InProc.SystemConsole

[<Fact(Skip = "registered, but skipped at runtime")>]
let isSkipped () : unit = failwith "a skipped test ran"

[<EntryPoint>]
let main args =
    ConsoleRunner.Run(args).GetAwaiter().GetResult()
