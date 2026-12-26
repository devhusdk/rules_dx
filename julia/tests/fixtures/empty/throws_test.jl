using Test: @test_throws, @testset

@testset "only a thrown exception" begin
    @test_throws ErrorException error("expected")
end
