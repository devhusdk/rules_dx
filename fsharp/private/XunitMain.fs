module internal RulesDx.XunitMain

[<EntryPoint>]
let main args =
    global.Xunit.Runner.InProc.SystemConsole.ConsoleRunner.Run(args).GetAwaiter().GetResult()
