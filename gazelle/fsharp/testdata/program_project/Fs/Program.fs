open Fs.Controllers

[<EntryPoint>]
let main _ =
    printfn "%d" (Controller.get ()).TemperatureC
    0
