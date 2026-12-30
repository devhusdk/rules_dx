using Test: @test, @testset
using DataDir: DataDir

@testset "a precompiled library finds its data through @__DIR__" begin
    @test Base.isprecompiled(Base.PkgId(DataDir)) == (Base.JLOptions().code_coverage == 0)
    @test DataDir.from_call() == "found\n"
    @test DataDir.from_constant() == "found\n"
    path = joinpath(DataDir.DIRECTORY, "data_dir.txt")
    child = `$(Base.julia_cmd()) --startup-file=no -e "print(read(ARGS[1], String))" $path`
    @test read(child, String) == "found\n"
end
