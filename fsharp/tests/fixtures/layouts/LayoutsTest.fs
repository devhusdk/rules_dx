// F# layouts fixture test; plain executable (exit code is the verdict).
module LayoutsTest

open Layouts

[<EntryPoint>]
let main _ =
    let order = { Item = { Label = "tea" }; Count = 2 }

    let got =
        sprintf "%d %s %s %d" (App.run ()) (Banner.show ()) order.Item.Label order.Count

    if got <> "42 hello world tea 2" then
        printfn "FAIL: got '%s'" got
        1
    else
        printfn "PASS"
        0
