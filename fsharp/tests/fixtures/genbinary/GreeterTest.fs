module GreeterTest

[<EntryPoint>]
let main _ =
    if Greeter.greet { Greeter.Name.Value = "test" } = "hello test" then
        0
    else
        1
