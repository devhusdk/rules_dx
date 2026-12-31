module DxJet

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

error_place(report) = (typeof(report), last(report.vst).file, last(report.vst).line)

function places_in(method, analyzer, places)
    return get!(places, method) do
        result = JET.analyze_method!(analyzer, method)
        return Set{Any}(error_place(found) for found in JET.get_reports(analyzer, result))
    end
end

is_checked(file, scratch) =
    startswith(file, joinpath(scratch, "")) &&
    !startswith(file, joinpath(scratch, "dx-jet", ""))

has_union(::Any) = false
has_union(::Union) = true
has_union(type::UnionAll) = has_union(Base.unwrap_unionall(type))
has_union(type::DataType) = any(has_union, type.parameters)

split_inside(report, entry) =
    hasproperty(report, :union_split) &&
    report.union_split > 0 &&
    !has_union(entry.linfo.specTypes)

is_unknown(type) = !(type isa Union) && !isconcretetype(type) && !(type <: Type)

function typed_source(linfo)
    linfo.def isa Method || return linfo.cache.inferred
    return first(Base.code_typed_by_type(linfo.specTypes; optimize = false)).first
end

resolve(statement, ::Any) = statement
resolve(id::Core.SSAValue, source) = resolve(source.code[id.id], source)
resolve(branch::Core.GotoIfNot, source) = resolve(branch.cond, source)

function argument_types(frame)
    source = typed_source(frame.linfo)
    checkbounds(Bool, source.code, frame.pc) || return []
    call = resolve(source.code[frame.pc], source)
    Meta.isexpr(call, :(=)) && (call = call.args[2])
    Meta.isexpr(call, :call) || return []
    known = Core.Compiler.sptypes_from_meth_instance(frame.linfo)
    return [
        Core.Compiler.widenconst(Core.Compiler.argextype(arg, source, known)) for
        arg in call.args
    ]
end

function is_guess(caller, callee)
    taken = Base.unwrap_unionall(callee.linfo.specTypes).parameters
    return any(zip(argument_types(caller), taken)) do (have, want)
        return is_unknown(have) && !(want isa Core.TypeofVararg) && !(have <: want)
    end
end

function is_unknown_comparison(report)
    report isa JET.NonBooleanCondErrorReport && report.t == Any[Missing] || return false
    types = argument_types(last(report.vst))
    return any(is_unknown, types) && !any(type -> type isa Union && Missing <: type, types)
end

# Why: JET follows an argument of unknown type into every method that could take it, so an error
# in one of them says nothing about the call.
follows_guess(report) =
    is_unknown_comparison(report) ||
    any(((caller, callee),) -> is_guess(caller, callee), zip(report.vst, report.vst[2:end]))

# Why: a library method that has the error for its declared argument types has it for every caller,
# and a union that the call does not pass in comes from the library. Only an error that the types of
# this call bring in belongs to the checked code.
function is_unrelated_error(report, scratch, analyzer, places)
    report isa JET.InferenceErrorReport || return false
    follows_guess(report) && return true
    caller = findlast(frame -> is_checked(String(frame.file), scratch), report.vst)
    (caller === nothing || caller == length(report.vst)) && return false
    split_inside(report, report.vst[caller+1]) && return true
    place = error_place(report)
    return any(report.vst[(caller+1):end]) do frame
        method = frame.linfo.def
        return method isa Method && place in places_in(method, analyzer, places)
    end
end

function add_include(scratch, include_path)
    staged = joinpath(scratch, "dx-jet", "rf", include_path)
    isdir(staged) && push!(LOAD_PATH, staged)
end

function main(config, scratch, report)
    settings = TOML.parsefile(config)
    foreach(inc -> add_include(scratch, inc), get(settings, "includes", String[]))
    # Why: Julia records the sources of a precompiled package as paths below a depot, so the tree
    # that holds the sources has to be a depot too.
    for depot in
        ["."; get(settings, "depots", String[]); get(settings, "precompiled", String[])]
        push!(DEPOT_PATH, normpath(joinpath(scratch, "dx-jet", "rf", depot)))
    end
    lines = String[]
    places = Dict{Method,Set{Any}}()
    for root in get(settings, "roots", String[])
        result = JET.report_file(
            joinpath(scratch, root);
            analyze_from_definitions = true,
            toplevel_logger = nothing,
            concretization_patterns = [
                :(const T_ = U_ where {P__}),
                :(T_ = U_ where {P__}),
            ],
            # Why: a helper that is written to throw is ordinary code, and JET ignores it in a package too.
            ignore_throws = true,
            # Why: the default stops a statement after 10 wall-clock seconds, so a slow host got a
            # finding that a fast one did not, and Bazel cached it.
            concretization_timeout = Inf,
        )
        analyzer = JET.JETAnalyzer(; ignore_throws = true)
        for found in JET.get_reports(result)
            is_unrelated_error(found, scratch, analyzer, places) && continue
            push!(lines, report_line(found, scratch))
        end
    end
    write(report, join(lines, "\n") * (isempty(lines) ? "" : "\n"))
    return 0
end

precompile(main, (String, String, String))
precompile(report_line, (JET.UndefVarErrorReport, String))
precompile(
    is_unrelated_error,
    (JET.UndefVarErrorReport, String, JET.BasicJETAnalyzer, Dict{Method,Set{Any}}),
)
precompile(
    JET.virtual_process,
    (JET.JETConcreteInterpreter{JET.BasicJETAnalyzer}, String, String, JET.ToplevelConfig),
)

end
