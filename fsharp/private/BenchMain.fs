module DxBench.BenchMain

open System.Reflection

[<EntryPoint>]
let main args =
    DxBench.BenchRunner.Run(Assembly.GetExecutingAssembly(), args)
