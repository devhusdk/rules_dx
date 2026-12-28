module internal RulesDx.NUnitMain

open System
open System.Reflection

[<EntryPoint>]
let main args =
    AppContext.SetSwitch("RulesDx.TestsRunning", true)

    let status =
        NUnitLite.AutoRun(Assembly.GetExecutingAssembly()).Execute(Array.append [| "--noresult" |] args)

    AppContext.SetSwitch("RulesDx.TestsRunning", false)
    status
