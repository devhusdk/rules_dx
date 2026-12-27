module Runners.XunitFailing

open System
open System.IO
open Xunit

[<Fact>]
let ``fails with the console replaced`` () =
    Console.SetOut(TextWriter.Null)
    Console.SetError(TextWriter.Null)
    Assert.Fail("the test ran")
