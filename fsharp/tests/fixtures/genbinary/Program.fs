module Program

open Greeter

[<EntryPoint>]
let main _ =
    let name: Name = "binary".ToName()
    printfn "%s" (greet name)
    0
