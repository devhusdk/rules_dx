module Web

open Microsoft.AspNetCore.Builder
open Microsoft.AspNetCore.Mvc

[<ApiController; Route "greeting">]
type GreetingController() =
    inherit ControllerBase()

    [<HttpGet>]
    member _.Get() = Greet.greet "web"

[<EntryPoint>]
let main argv =
    let app = (WebApplication.CreateBuilder argv).Build()
    app.Run()
    0
