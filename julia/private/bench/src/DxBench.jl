module DxBench

export run_benchmarks

function json_string(s::AbstractString)
    io = IOBuffer()
    write(io, '"')
    for c in s
        if c == '"' || c == '\\'
            write(io, '\\', c)
        elseif c < ' '
            write(io, "\\u", string(UInt16(c), base = 16, pad = 4))
        else
            write(io, c)
        end
    end
    write(io, '"')
    return String(take!(io))
end

function run_benchmarks(cases; seconds = 0.5)
    results = String[]
    measuring = get(ENV, "DX_BENCH", "") == "1"
    for (name, fn) in cases
        measuring && fn()
        times = Float64[]
        deadline = time_ns() + round(UInt64, seconds * 1.0e9)
        while isempty(times) || (
            measuring &&
            (length(times) < 20 || (length(times) < 1000 && time_ns() < deadline))
        )
            start = time_ns()
            fn()
            push!(times, (time_ns() - start) / 1.0e9)
        end
        mean = sum(times) / length(times)
        variance =
            length(times) > 1 ? sum((t - mean)^2 for t in times) / (length(times) - 1) : 0.0
        push!(
            results,
            string(
                "{\"name\":",
                json_string(string(name)),
                ",\"unit\":\"s\",\"mean\":",
                mean,
                ",\"stddev\":",
                sqrt(variance),
                ",\"iterations\":",
                length(times),
                "}",
            ),
        )
    end
    dir = get(ENV, "TEST_UNDECLARED_OUTPUTS_DIR", nothing)
    dir === nothing && error("TEST_UNDECLARED_OUTPUTS_DIR is not set")
    open(joinpath(dir, "dx-bench.json"), "w") do io
        write(io, "{\"schema\":\"dx-bench/v1\",\"results\":[", join(results, ","), "]}")
    end
    return length(results)
end

end
