@noinline clobber(p::Ptr{Int}) = (unsafe_store!(p, 666); nothing)
@noinline work(n::Int) = (ccall(:jl_cpu_pause, Cvoid, ()); nothing)
@noinline fail(p::Ptr{Int}) = throw(ErrorException(string("value ", unsafe_load(p))))
function f(n::Int, bad::Bool)
    r = Ref(42)
    GC.@preserve r begin
        p = Ptr{Int}(pointer_from_objref(r))
        GC.@preserve r begin
            for i in 1:n
                work(i)
            end
        end
        if bad
            s = Ref(1)
            GC.@preserve s clobber(Ptr{Int}(pointer_from_objref(s)))
            fail(p)
        end
        unsafe_load(p)
    end
end
println(f(3, false))
try; f(3, true); catch e; println(e.msg); end
