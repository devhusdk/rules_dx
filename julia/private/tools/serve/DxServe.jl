module DxServe

using PrecompileTools: @compile_workload

const SERVE = "--dx-serve"
const ESCAPES = Dict('b' => '\b', 'f' => '\f', 'n' => '\n', 'r' => '\r', 't' => '\t')

blank(text, at) = something(findnext(!isspace, text, at), ncodeunits(text) + 1)

function json_value(text, at)
    at = blank(text, at)
    text[at] == '"' && return json_string(text, at)
    text[at] == '[' && return json_array(text, at)
    text[at] == '{' && return json_object(text, at)
    error("unexpected character in a request: $(text[at])")
end

function json_string(text, at)
    out = IOBuffer()
    at = nextind(text, at)
    while text[at] != '"'
        c = text[at]
        if c == '\\'
            at = nextind(text, at)
            c = get(ESCAPES, text[at], text[at])
            if text[at] == 'u'
                c = Char(parse(UInt16, SubString(text, at + 1, at + 4); base = 16))
                at += 4
            end
        end
        print(out, c)
        at = nextind(text, at)
    end
    return String(take!(out)), nextind(text, at)
end

function json_items(item, text, at, close)
    at = blank(text, nextind(text, at))
    while text[at] != close
        at = blank(text, item(at))
        text[at] == ',' && (at = blank(text, nextind(text, at)))
    end
    return nextind(text, at)
end

function json_array(text, at)
    values = Any[]
    after = json_items(text, at, ']') do from
        value, next = json_value(text, from)
        push!(values, value)
        return next
    end
    return values, after
end

function json_object(text, at)
    fields = Dict{String,Any}()
    after = json_items(text, at, '}') do from
        key, colon = json_string(text, from)
        value, next = json_value(text, nextind(text, blank(text, colon)))
        fields[key] = value
        return next
    end
    return fields, after
end

function captured(run)
    mktemp() do out_path, out
        mktemp() do err_path, err
            code = redirect_stdio(; stdout = out, stderr = err) do
                try
                    run()
                catch failure
                    println(stderr, sprint(showerror, failure))
                    2
                end
            end
            flush(out)
            flush(err)
            return code, read(out_path), read(err_path)
        end
    end
end

function answer(cli, request)
    argv = Vector{String}(request["argv"])
    env = get(request, "env", Dict{String,Any}())
    return captured() do
        withenv(env...) do
            cd(() -> cli(argv), request["cwd"])
        end
    end
end

function serve(cli, requests, replies)
    for line in eachline(requests)
        request, _ = json_object(line, 1)
        code, out, err = answer(cli, request)
        held = fld(Sys.maxrss() * 1000, Sys.total_memory())
        write(replies, "ran $code $(length(out)) $(length(err)) $held\n", out, err)
        flush(replies)
    end
end

function main(cli, args = ARGS)
    args == [SERVE] || return cli(args)
    replies = fdio(Base.cconvert(Cint, Libc.dup(RawFD(1))), true)
    redirect_stdout(stderr)
    serve(cli, stdin, replies)
    return 0
end

@compile_workload begin
    request = "{\"argv\":[\"a\\n\\u0001\"],\"cwd\":$(repr(pwd())),\"env\":{\"DX_SERVE\":\"1\"}}"
    serve(length, IOBuffer("$request\n"), IOBuffer())
end

end
