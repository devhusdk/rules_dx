using JET: JET
using Test: @test, @testset

function times_out(statement, limit)
    result = JET.report_text(
        statement,
        "statement.jl";
        toplevel_logger = nothing,
        concretization_patterns = [:(T_ = U_)],
        concretization_timeout = limit,
    )
    report = result.res.toplevel_error_report
    report === nothing || report isa JET.ConcretizationTimeoutErrorReport || error(report)
    return report !== nothing
end

@testset "a top-level statement" begin
    waits(seconds) = "value = (Libc.systemsleep($seconds); length(string(1)))"
    compiles_what_the_next_one_runs = waits(0)
    @test !times_out(compiles_what_the_next_one_runs, Inf)
    @test !times_out(waits(3), 2)
    works = "value = (while true end; 1)"
    @test times_out(works, 0.1)
    keeps_waiting = "value = (while true Libc.systemsleep(0.01) end; 1)"
    @test times_out(keeps_waiting, 0.1)
end
