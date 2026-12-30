using Test: @test, @testset
using SourceDir: SourceDir

@testset "a library loaded from source finds its data through @__DIR__" begin
    @test SourceDir.from_call() == "found\n"
end
