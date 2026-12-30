using Test: @test, @testset
using DataDir: DataDir

@testset "a precompiled library finds its data through pkgdir" begin
    @test read(joinpath(something(pkgdir(DataDir)), "src", "data_dir.txt"), String) ==
          "found\n"
end
