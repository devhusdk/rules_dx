module internal RulesDx.NUnitMain

open System.Reflection

[<EntryPoint>]
let main args =
    NUnitLite.AutoRun(Assembly.GetExecutingAssembly()).Execute(Array.append [| "--noresult" |] args)
