using DxBench: run_benchmarks
using Test: @test, @testset

@testset "report" begin
    dir = mktempdir()
    withenv("TEST_UNDECLARED_OUTPUTS_DIR" => dir) do
        @test run_benchmarks(["noop" => () -> 1]; seconds = 0.05) == 1
    end
    report = read(joinpath(dir, "dx-bench.json"), String)
    @test occursin("\"schema\":\"dx-bench/v1\"", report)
    @test occursin("\"name\":\"noop\"", report)
end

@testset "runs per case" begin
    for (value, once) in (nothing => true, "1" => false)
        runs = 0
        withenv("TEST_UNDECLARED_OUTPUTS_DIR" => mktempdir(), "DX_BENCH" => value) do
            run_benchmarks(["count" => () -> runs += 1]; seconds = 0.0)
        end
        @test (runs == 1) == once
    end
end

@testset "escaped names" begin
    dir = mktempdir()
    withenv("TEST_UNDECLARED_OUTPUTS_DIR" => dir) do
        run_benchmarks(["a\tb\n\"c\"\\" => () -> 1]; seconds = 0.05)
    end
    report = read(joinpath(dir, "dx-bench.json"), String)
    @test occursin("\"name\":\"a\\u0009b\\u000a\\\"c\\\"\\\\\"", report)
end
