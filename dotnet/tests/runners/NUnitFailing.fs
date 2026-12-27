module Runners.NUnitFailing

open NUnit.Framework

[<Test>]
let ``fails`` () = Assert.Fail("the test ran")
