module Runners.NUnitFiltered

open NUnit.Framework

[<Test>]
let Passes () = ()

[<Test>]
let Fails () : unit = failwith "the filtered test ran"
