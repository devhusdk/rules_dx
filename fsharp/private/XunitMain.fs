module internal RulesDx.XunitMain

open System

let private selected (only: string) =
    if String.IsNullOrEmpty only then
        Some [||]
    else
        let patterns =
            only.Split('|')
            |> Array.map (fun part ->
                let first = part.StartsWith("^", StringComparison.Ordinal)
                let last = part.EndsWith("$", StringComparison.Ordinal)
                let start = if first then 1 else 0

                let name =
                    part
                        .Substring(start, part.Length - start - (if last then 1 else 0))
                        .Replace("\\.", ".")
                        .Replace('#', '.')

                if name.IndexOfAny("\\()[]{}*+?^$".ToCharArray()) >= 0 then
                    None
                else
                    Some((if first then "" else "*") + name + (if last then "" else "*")))

        if Array.forall Option.isSome patterns then
            Some(patterns |> Array.collect (fun pattern -> [| "-method"; pattern.Value |]))
        else
            None

[<EntryPoint>]
let main args =
    match selected (Environment.GetEnvironmentVariable "TESTBRIDGE_TEST_ONLY") with
    | None ->
        eprintfn "xunit selects by name: --test_filter takes Class#method names, ^, $ and |."
        1
    | Some filter ->
        AppContext.SetSwitch("RulesDx.TestsRunning", true)

        let status =
            global.Xunit.Runner.InProc.SystemConsole.ConsoleRunner
                .Run(Array.append args filter)
                .GetAwaiter()
                .GetResult()

        AppContext.SetSwitch("RulesDx.TestsRunning", false)
        status
