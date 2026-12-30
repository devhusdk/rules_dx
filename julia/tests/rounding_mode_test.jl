using Test: @test, @testset

const MODES = (
    (Base.Rounding.JL_FE_UPWARD, nextfloat(1 / 3)),
    (Base.Rounding.JL_FE_DOWNWARD, 1 / 3),
    (Base.Rounding.JL_FE_TOWARDZERO, 1 / 3),
    (Base.Rounding.JL_FE_TONEAREST, 1 / 3),
)

@noinline divided(one, three) = one[] / three[]

function in_mode(mode)
    refused = @ccall jl_set_fenv_rounding(mode::Int32)::Int32
    quotient = divided(Ref(1.0), Ref(3.0))
    active = @ccall jl_get_fenv_rounding()::Int32
    @ccall jl_set_fenv_rounding(Base.Rounding.JL_FE_TONEAREST::Int32)::Int32
    return refused, quotient, active
end

@testset "the runtime knows the rounding modes of the system image" begin
    for (mode, quotient) in MODES
        @test in_mode(mode) == (0, quotient, mode)
    end
    @test first(in_mode(1)) != 0
end
