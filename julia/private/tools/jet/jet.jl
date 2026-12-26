function option(args, name)
    index = findfirst(==(name), args)
    (index === nothing || index == length(args)) && return nothing
    return args[index+1]
end

# Why: loading JET takes seconds, and a usage error does not need it.
const OPTIONS = map(name -> option(ARGS, name), ("--config", "--scratch", "--report"))
if any(isnothing, OPTIONS)
    println(stderr, "usage: jet.jl --config CONFIG --scratch DIR --report OUT")
    exit(2)
end

import TOML
import JET

const REPORT_VERSION = 1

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

one_line(text) = join(filter(!isempty, strip.(eachsplit(text, '\n'))), ' ')

function toplevel_message(report)
    report isa JET.ActualErrorWrapped && return one_line(sprint(showerror, report.err))
    text = sprint(JET.print_report, report; context = :summary_line => true)
    return first(eachsplit(text, '\n'))
end

function report_line(report, scratch)
    kind = replace(String(nameof(typeof(report))), r"Report$" => "")
    if report isa JET.InferenceErrorReport
        frames = [(String(frame.file), Int(frame.line)) for frame in report.vst]
        message = sprint(JET.print_report_message, report)
    else
        frames = [(report.file, report.line)]
        message = replace(toplevel_message(report), joinpath(scratch, "") => "")
    end
    message = replace(message, r"Main\.var\"##JETVirtualModule#\d+\"\." => "")
    parts = String[]
    for (file, line) in frames
        push!(parts, "{\"file\":$(json_string(file)),\"line\":$line}")
    end
    return "{\"v\":$REPORT_VERSION,\"kind\":$(json_string(kind)),\"message\":$(json_string(message)),\"frames\":[$(join(parts, ","))]}"
end

function add_include(scratch, include_path)
    staged = joinpath(scratch, "dx-jet", "rf", include_path)
    isdir(staged) && push!(LOAD_PATH, staged)
end

function main(config, scratch, report)
    settings = TOML.parsefile(config)
    foreach(inc -> add_include(scratch, inc), get(settings, "includes", String[]))
    for depot in get(settings, "depots", String[])
        push!(DEPOT_PATH, joinpath(scratch, "dx-jet", "rf", depot))
    end
    lines = String[]
    for root in get(settings, "roots", String[])
        result = JET.report_file(
            joinpath(scratch, root);
            analyze_from_definitions = true,
            toplevel_logger = nothing,
        )
        for found in JET.get_reports(result)
            push!(lines, report_line(found, scratch))
        end
    end
    write(report, join(lines, "\n") * (isempty(lines) ? "" : "\n"))
    return 0
end

try
    exit(main(OPTIONS...))
catch err
    println(stderr, "jet.jl: error: $(sprint(showerror, err))")
    exit(2)
end
