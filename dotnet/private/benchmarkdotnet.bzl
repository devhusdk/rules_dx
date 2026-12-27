"""The BenchmarkDotNet packages and the runner the bench macros add to deps."""

visibility(["//csharp/private", "//dotnet/private/bench", "//dotnet/private/quality", "//fsharp/private"])

BENCHMARKDOTNET_CLOSURE = [
    Label("@nuget//benchmarkdotnet"),
    Label("@nuget//benchmarkdotnet.annotations"),
    Label("@nuget//commandlineparser"),
    Label("@nuget//gee.external.capstone"),
    Label("@nuget//iced"),
    Label("@nuget//microsoft.codeanalysis.analyzers"),
    Label("@nuget//microsoft.codeanalysis.csharp"),
    Label("@nuget//microsoft.codeanalysis.common"),
    Label("@nuget//microsoft.diagnostics.netcore.client"),
    Label("@nuget//microsoft.diagnostics.runtime"),
    Label("@nuget//microsoft.diagnostics.tracing.traceevent"),
    Label("@nuget//microsoft.dotnet.platformabstractions"),
    Label("@nuget//microsoft.extensions.dependencyinjection"),
    Label("@nuget//microsoft.extensions.dependencyinjection.abstractions"),
    Label("@nuget//microsoft.extensions.logging"),
    Label("@nuget//microsoft.extensions.logging.abstractions"),
    Label("@nuget//microsoft.extensions.options"),
    Label("@nuget//microsoft.extensions.primitives"),
    Label("@nuget//microsoft.win32.registry"),
    Label("@nuget//perfolizer"),
    Label("@nuget//pragmastat"),
    Label("@nuget//system.codedom"),
    Label("@nuget//system.collections.immutable"),
    Label("@nuget//system.diagnostics.diagnosticsource"),
    Label("@nuget//system.management"),
    Label("@nuget//system.reflection.metadata"),
    Label("@nuget//system.reflection.typeextensions"),
    Label("@nuget//system.runtime.compilerservices.unsafe"),
    Label("@nuget//system.security.accesscontrol"),
    Label("@nuget//system.security.principal.windows"),
    Label("@nuget//system.text.json"),
]

BENCHMARKDOTNET = BENCHMARKDOTNET_CLOSURE + [Label("//dotnet/private/bench:dx_bench_runner")]
