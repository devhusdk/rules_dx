using Distributed: @everywhere, addprocs, remotecall_fetch
using Test: Test, @testset

const WORKER = only(addprocs(1))
@everywhere using Test: @test

@testset "a result of another process" begin
    Test.record(Test.get_testset(), remotecall_fetch(() -> @test(true), WORKER))
end
