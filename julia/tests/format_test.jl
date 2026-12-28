import JuliaFormatter
using Runfiles: rlocation
using Test: @test, @testset

module Tool
exit(::Any) = nothing
function main end
end

const SCRIPT = something(rlocation(ENV["DX_JULIA_FORMAT"]))

redirect_stderr(devnull) do
    Base.include(Tool, SCRIPT)
end

function JuliaFormatter.format_text(text::String)
    occursin("boom", text) && error("formatter broke")
    return invoke(JuliaFormatter.format_text, Tuple{AbstractString}, text)
end

function captured(action)
    out = joinpath(ENV["TEST_TMPDIR"], "out")
    err = joinpath(ENV["TEST_TMPDIR"], "err")
    status = open(out, "w") do stdout_io
        open(err, "w") do stderr_io
            redirect_stdout(stdout_io) do
                redirect_stderr(action, stderr_io)
            end
        end
    end
    return status, read(out, String), read(err, String)
end

@testset "a file the formatter fails on is named and the others are still formatted" begin
    broken = joinpath(ENV["TEST_TMPDIR"], "broken.jl")
    dirty = joinpath(ENV["TEST_TMPDIR"], "dirty.jl")
    write(broken, "boom = 1\n")
    write(dirty, "x  =  1\n")
    status, out, err = captured() do
        Base.invokelatest(Tool.main, ["--apply", broken, dirty])
    end
    @test status == 1
    @test out == "$dirty\n"
    @test occursin("$broken: error: formatter broke", err)
    @test read(dirty, String) == "x = 1\n"
    @test read(broken, String) == "boom = 1\n"
end
