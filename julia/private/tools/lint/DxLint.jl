module DxLint

import Pkg, REPL
using PrecompileTools: @compile_workload
using JuliaWorkspaces:
    JuliaWorkspaces,
    DynamicOff,
    JuliaWorkspace,
    SourceText,
    TextFile,
    get_diagnostics_blocking

const filepath2uri = JuliaWorkspaces.URIs2.filepath2uri
const REPORT_VERSION = 1

function option(args, name)
    index = findfirst(==(name), args)
    (index === nothing || index == length(args)) && return nothing
    return args[index+1]
end

function parse_args(args)
    root = option(args, "--root")
    scratch = option(args, "--scratch")
    report = option(args, "--report")
    config = option(args, "--config")
    files = String[]
    index = 1
    while index <= length(args)
        if args[index] in ("--root", "--scratch", "--report", "--config")
            index += 2
        else
            push!(files, args[index])
            index += 1
        end
    end
    (any(isnothing, (root, scratch, report, config)) || isempty(files)) && return nothing
    return (; root, scratch, report, config, files)
end

function json_string(s::AbstractString)
    io = IOBuffer()
    write(io, '"')
    for c in s
        if c == '"'
            write(io, "\\\"")
        elseif c == '\\'
            write(io, "\\\\")
        elseif c == '\n'
            write(io, "\\n")
        elseif c == '\r'
            write(io, "\\r")
        elseif c == '\t'
            write(io, "\\t")
        elseif c < ' '
            write(io, "\\u", string(UInt16(c), base = 16, pad = 4))
        else
            write(io, c)
        end
    end
    write(io, '"')
    return String(take!(io))
end

function line_col(text::String, byte::Int)
    byte = clamp(byte, 1, ncodeunits(text) + 1)
    line = 1
    line_start = 1
    index = 1
    while index < byte
        if text[index] == '\n'
            line += 1
            line_start = nextind(text, index)
        end
        index = nextind(text, index)
    end
    prefix = text[line_start:prevind(text, byte)]
    return line, length(prefix) + 1
end

function common_dir(files)
    parts = [splitpath(dirname(abspath(file))) for file in files]
    common = parts[1]
    for other in parts[2:end]
        keep = 0
        while keep < min(length(common), length(other)) && common[keep+1] == other[keep+1]
            keep += 1
        end
        common = common[1:keep]
    end
    return isempty(common) ? "/" : joinpath(common...)
end

function report_line(file, text, diagnostic)
    line, col = line_col(text, first(diagnostic.range))
    rule = diagnostic.code === nothing ? "lint" : String(diagnostic.code)
    severity = String(diagnostic.severity)
    return string(
        "{\"v\":$REPORT_VERSION,\"file\":$(json_string(file)),\"line\":$line,\"col\":$col,",
        "\"severity\":$(json_string(severity)),\"rule\":$(json_string(rule)),\"message\":$(json_string(diagnostic.message))}",
    )
end

function check_config(diagnostics, uri, text)
    found = get(diagnostics, uri, nothing)
    (found === nothing || isempty(found)) && return
    lines = map(sort(found; by = d -> first(d.range))) do diagnostic
        line, col = line_col(text, first(diagnostic.range))
        "JuliaLint.toml:$line:$col: $(diagnostic.message)"
    end
    error(join(lines, "\n"))
end

function main((; root, scratch, report, config, files))
    mkpath(scratch)
    workspace = JuliaWorkspace(
        dynamic = DynamicOff,
        symbolcache_download = false,
        resolve_workspace_environments = false,
        store_path = scratch,
    )
    texts = Dict{Any,Tuple{String,String}}()
    config_uri = filepath2uri(joinpath(abspath(root), "JuliaLint.toml"))
    config_text = read(config, String)
    project = common_dir(files)
    textfiles = TextFile[
        TextFile(filepath2uri(joinpath(project, "Project.toml")), SourceText("", "toml")),
        TextFile(
            filepath2uri(joinpath(project, "Manifest.toml")),
            SourceText("manifest_format = \"2.0\"\n", "toml"),
        ),
        TextFile(config_uri, SourceText(config_text, "toml")),
    ]
    for file in files
        text = read(file, String)
        uri = filepath2uri(abspath(file))
        texts[uri] = (file, text)
        push!(textfiles, TextFile(uri, SourceText(text, "julia")))
    end
    JuliaWorkspaces.add_files!(workspace, textfiles)
    diagnostics = get_diagnostics_blocking(workspace)
    check_config(diagnostics, config_uri, config_text)
    lines = String[]
    for file in files
        uri = filepath2uri(abspath(file))
        found = get(diagnostics, uri, nothing)
        found === nothing && continue
        for diagnostic in sort(found; by = d -> first(d.range))
            push!(lines, report_line(file, texts[uri][2], diagnostic))
        end
    end
    write(report, join(lines, "\n") * (isempty(lines) ? "" : "\n"))
    return 0
end

function cli(args)
    parsed = parse_args(args)
    if parsed === nothing
        println(
            stderr,
            "usage: lint.jl --root DIR --scratch DIR --report OUT --config JuliaLint.toml FILE...",
        )
        return 2
    end
    try
        return main(parsed)
    catch err
        println(stderr, "lint.jl: error: $(sprint(showerror, err))")
        return 2
    end
end

function workload(dir)
    source = joinpath(dir, "workload.jl")
    config = joinpath(dir, "JuliaLint.toml")
    write(source, "function workload()\n    unused = 1\n    return nothing\nend\n")
    write(config, "")
    return cli([
        "--root",
        dir,
        "--scratch",
        joinpath(dir, "scratch"),
        "--report",
        joinpath(dir, "report.jsonl"),
        "--config",
        config,
        source,
    ])
end

@compile_workload mktempdir(workload)

end
