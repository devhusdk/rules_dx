module internal RulesDx.NUnitMain

open System
open System.Reflection

[<EntryPoint>]
let main args =
    AppContext.SetSwitch("RulesDx.TestsRunning", true)

    let where =
        match Environment.GetEnvironmentVariable "TESTBRIDGE_TEST_ONLY" with
        | null
        | "" -> [||]
        | only ->
            let pattern = only.Replace('#', '.').Replace("\\", "\\\\").Replace("'", "\\'")
            [| "--where=test =~ '" + pattern + "'" |]

    let status =
        NUnitLite.AutoRun(Assembly.GetExecutingAssembly()).Execute(Array.concat [ [| "--noresult" |]; args; where ])

    AppContext.SetSwitch("RulesDx.TestsRunning", false)
    status
