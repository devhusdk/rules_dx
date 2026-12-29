module FSharpLintRunner

open System
open System.IO
open System.Reflection.PortableExecutable
open System.Text.Json
open FSharp.Compiler.CodeAnalysis
open FSharp.Compiler.Diagnostics
open FSharp.Compiler.Text
open FSharpLint.Application

type Context =
    {
        Assembly: string
        Defines: string list
        LangVersion: string
        Refs: string list
        Sources: string list
    }

type private Options =
    {
        Config: string option
        Context: string option
        Files: string list
    }

let private parse (argv: string[]) =
    let rec go options args =
        match args with
        | "--config" :: path :: rest -> go { options with Config = Some path } rest
        | "--context" :: path :: rest -> go { options with Context = Some path } rest
        | [ flag ] when flag.StartsWith "--" -> Error(sprintf "%s needs a value" flag)
        | file :: rest ->
            go
                { options with
                    Files = file :: options.Files
                }
                rest
        | [] ->
            Ok
                { options with
                    Files = List.rev options.Files
                }

    go
        {
            Config = None
            Context = None
            Files = []
        }
        (List.ofArray argv)

let private readContext (path: string) =
    let options = JsonSerializerOptions(PropertyNameCaseInsensitive = true)
    let context = JsonSerializer.Deserialize<Context>(File.ReadAllText path, options)

    { context with
        Refs = context.Refs |> List.map Path.GetFullPath
        Sources = context.Sources |> List.map Path.GetFullPath
    }

let private write path severity rule message (range: range) =
    let record =
        {|
            path = path
            severity = severity
            rule = rule
            message = message
            startLine = range.StartLine
            startColumn = range.StartColumn + 1
            endLine = range.EndLine
            endColumn = range.EndColumn + 1
        |}

    Console.Out.WriteLine(JsonSerializer.Serialize record)

let private emit (path: string) (warning: FSharpLint.Framework.Suggestion.LintWarning) =
    write path "warning" warning.RuleIdentifier warning.Details.Message warning.Details.Range

let private isManaged (path: string) =
    use stream = File.OpenRead path
    use reader = new PEReader(stream)
    reader.HasMetadata

let private frameworkReferences (explicit: string list) =
    let named = explicit |> List.map Path.GetFileName |> Set.ofList
    let directory = Runtime.InteropServices.RuntimeEnvironment.GetRuntimeDirectory()

    Directory.GetFiles(directory, "*.dll")
    |> Array.filter (fun path ->
        let name = Path.GetFileName path

        not (named.Contains name)
        && (name.StartsWith "System."
            || name.StartsWith "Microsoft."
            || name = "netstandard.dll"
            || name = "mscorlib.dll"
            || name = "WindowsBase.dll"))
    |> Array.filter isManaged
    |> List.ofArray

let private isError (diagnostic: FSharpDiagnostic) =
    diagnostic.Severity = FSharpDiagnosticSeverity.Error

let private lintAll (options: Options) (context: Context) =
    let failed = ref false

    let reportProgress progress =
        match progress with
        | Lint.ProjectProgress.Failed(file, error) ->
            failed.Value <- true
            eprintfn "fsharplint: %s: %s" file (string error)
        | _ -> ()

    let parameters =
        { Lint.OptionalLintParameters.Default with
            ReportLinterProgress = Some reportProgress
            Configuration =
                match options.Config with
                | Some path -> Lint.ConfigurationParam.FromFile path
                | None -> Lint.ConfigurationParam.Default
        }

    let checker = FSharpChecker.Create(keepAssemblyContents = true)

    let arguments =
        [|
            yield "--noframework"
            yield "--nologo"
            yield "--targetprofile:netcore"
            yield "--out:" + context.Assembly + ".dll"

            for symbol in context.Defines do
                yield "--define:" + symbol

            if context.LangVersion <> "" then
                yield "--langversion:" + context.LangVersion

            for reference in frameworkReferences context.Refs @ context.Refs do
                yield "-r:" + reference

            yield! context.Sources
        |]

    let project =
        checker.GetProjectOptionsFromCommandLineArgs("dx-fsharplint.fsproj", arguments)

    let projectResults = checker.ParseAndCheckProject project |> Async.RunSynchronously

    let mutable syntax = Set.empty

    for file in options.Files do
        let parsed, checkAnswer =
            checker.GetBackgroundCheckResultsForFileInProject(file, project)
            |> Async.RunSynchronously

        let errors = parsed.Diagnostics |> Array.filter isError

        if errors.Length > 0 then
            syntax <- syntax.Add(Path.GetFullPath file)

            for error in errors do
                write file "error" (sprintf "FS%04d" error.ErrorNumber) error.Message error.Range
        else
            let information =
                {
                    Lint.ParsedFileInformation.Ast = parsed.ParseTree
                    Lint.ParsedFileInformation.Source = File.ReadAllText file
                    Lint.ParsedFileInformation.TypeCheckResults = Some checkAnswer
                    Lint.ParsedFileInformation.ProjectCheckResults = Some projectResults
                }

            match Lint.lintParsedFile parameters information file with
            | LintResult.Success warnings ->
                for warning in warnings do
                    emit file warning
            | LintResult.Failure failure ->
                failed.Value <- true
                eprintfn "fsharplint: %s: %s" file failure.Description

    for error in projectResults.Diagnostics |> Array.filter isError do
        if not (syntax.Contains(Path.GetFullPath error.FileName)) then
            failed.Value <- true
            eprintfn "fsharplint: %s: FS%04d: %s" error.FileName error.ErrorNumber error.Message

    failed.Value

[<EntryPoint>]
let main argv =
    match Environment.GetEnvironmentVariable "FSHARPLINT_CWD" with
    | null
    | "" -> ()
    | work -> Environment.CurrentDirectory <- work

    match parse argv with
    | Error message ->
        eprintfn "fsharplint: %s" message
        2
    | Ok { Files = [] } ->
        eprintfn "fsharplint: no files to lint"
        2
    | Ok { Context = None } ->
        eprintfn "fsharplint: no compile context; pass the target's context file with --context"
        2
    | Ok({ Context = Some path } as options) ->
        let context = readContext path
        let compiled = Set.ofList context.Sources

        match options.Files |> List.tryFind (Path.GetFullPath >> compiled.Contains >> not) with
        | Some file ->
            eprintfn "fsharplint: %s is not in the compile context" file
            2
        | None -> if lintAll options context then 1 else 0
