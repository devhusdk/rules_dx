module internal RulesDx.XunitV2Main

open System
open System.Reflection
open System.Threading
open Xunit.Runners

[<EntryPoint>]
let main args =
    if args.Length > 0 then
        eprintfn "xunit_v2 takes no test arguments."
        exit 1

    let failed = ref 0
    let output = Console.Out
    let errors = Console.Error
    use finished = new ManualResetEventSlim()

    use runner =
        AssemblyRunner.WithoutAppDomain(Assembly.GetExecutingAssembly().Location)

    match Environment.GetEnvironmentVariable "TESTBRIDGE_TEST_ONLY" with
    | null
    | "" -> ()
    | only ->
        let pattern = Text.RegularExpressions.Regex only

        runner.TestCaseFilter <-
            Func<_, _>(fun test ->
                pattern.IsMatch(test.TestMethod.TestClass.Class.Name + "#" + test.TestMethod.Method.Name))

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
