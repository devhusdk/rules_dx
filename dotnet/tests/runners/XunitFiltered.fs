module Runners.XunitFiltered

open Xunit

[<Fact>]
let Passes () = ()

[<Fact>]
let Fails () : unit = failwith "the filtered test ran"
