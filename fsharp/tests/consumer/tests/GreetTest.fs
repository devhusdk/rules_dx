module GreetTest

open Greet

[<EntryPoint>]
let main _ =
    if greet "world" <> "hello world" then
        1
    else
        printfn "PASS"
        0
