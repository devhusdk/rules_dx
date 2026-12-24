using Test: @test, @testset

@testset "the entrypoint comes from its compile cache" begin
    entrypoint = Base.PkgId("RulesJuliaInit")
    @test haskey(Base.loaded_modules, entrypoint)
    @test get(Base.pkgorigins, entrypoint, Base.PkgOrigin()).cachepath !== nothing
end
