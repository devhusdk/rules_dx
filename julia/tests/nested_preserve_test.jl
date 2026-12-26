using Test: @test, @test_throws, @testset

@noinline overwrite(slot::Ptr{Int}) = (unsafe_store!(slot, 666); nothing)
@noinline work(::Int) = (ccall(:jl_cpu_pause, Cvoid, ()); nothing)
@noinline fail(slot::Ptr{Int}) = throw(ErrorException(string("value ", unsafe_load(slot))))

function preserved(rounds::Int, failing::Bool)
    kept = Ref(42)
    GC.@preserve kept begin
        slot = Ptr{Int}(pointer_from_objref(kept))
        GC.@preserve kept begin
            for round in 1:rounds
                work(round)
            end
        end
        if failing
            other = Ref(1)
            GC.@preserve other overwrite(Ptr{Int}(pointer_from_objref(other)))
            fail(slot)
        end
        unsafe_load(slot)
    end
end

@testset "an object stays alive in every block of the outer of two nested GC.@preserve" begin
    @test preserved(3, false) == 42
    @test_throws ErrorException("value 42") preserved(3, true)
end
