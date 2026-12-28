module ExitTest.ExitingTests

open NUnit.Framework

[<Test>]
let exits () : unit = exit 0
