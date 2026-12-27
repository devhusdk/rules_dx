module internal RulesDx.XunitV2Main

open System
open System.Reflection
open System.Threading
open Xunit.Runners

[<EntryPoint>]
let main _ =
    let failed = ref 0
    let output = Console.Out
    let errors = Console.Error
    use finished = new ManualResetEventSlim()

    use runner =
        AssemblyRunner.WithoutAppDomain(Assembly.GetExecutingAssembly().Location)

    runner.OnTestFailed <-
        Action<_>(fun test ->
            errors.WriteLine("{0}: {1}\n{2}", test.TestDisplayName, test.ExceptionMessage, test.ExceptionStackTrace))

    runner.OnErrorMessage <-
        Action<_>(fun error ->
            Interlocked.Increment(failed) |> ignore
            errors.WriteLine("{0}: {1}\n{2}", error.ExceptionType, error.ExceptionMessage, error.ExceptionStackTrace))

    runner.OnExecutionComplete <-
        Action<_>(fun result ->
            Interlocked.Add(failed, result.TestsFailed) |> ignore

            output.WriteLine(
                "{0} tests, {1} failed, {2} skipped",
                result.TotalTests,
                result.TestsFailed,
                result.TestsSkipped
            )

            finished.Set())

    runner.Start()
    finished.Wait()

    SpinWait.SpinUntil((fun () -> runner.Status = AssemblyRunnerStatus.Idle), -1)
    |> ignore

    if failed.Value = 0 then 0 else 1
