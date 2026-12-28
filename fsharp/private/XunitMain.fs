module internal RulesDx.XunitMain

open System

[<EntryPoint>]
let main args =
    AppContext.SetSwitch("RulesDx.TestsRunning", true)

    let status =
        global.Xunit.Runner.InProc.SystemConsole.ConsoleRunner.Run(args).GetAwaiter().GetResult()

    AppContext.SetSwitch("RulesDx.TestsRunning", false)
    status
