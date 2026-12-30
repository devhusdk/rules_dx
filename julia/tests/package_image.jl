address_order(addresses) = """
let addresses = UInt.($addresses)
    println(evalpoly(UInt64(2), addresses[1:63] .< addresses[2:64]))
end
"""

malloc_holes(size) = """
let first = parse(Int, ENV["DX_TICKS"])
    holes = [Libc.malloc(size) for _ in 1:20_000 for size in $(size-40:16:size+88)][1:2:end]
    foreach(i -> Libc.free(holes[abs(i)]), first:first+length(holes)-1)
    $(address_order("[Libc.malloc($size) for _ in 1:64]"))
end
"""

const PACKAGES = Dict(
    "Churn" => """
    module Churn
    const KEPT = Any[]
    for i in 1:100_000
        ids = IdDict{Any,Int}(Ref(j) => j for j in 1:4)
        i % 1_000 == 0 && push!(KEPT, ids)
    end
    println(Base.gc_num().pause)
    end
    """,
    "Leftover" => """
    module Leftover
    const BOXED = Ref{Any}()
    box(ticks::UInt64) = (BOXED[] = ticks; nothing)
    let ticks = parse(UInt64, ENV["DX_TICKS"])
        box(ticks)
        println(@allocated box(ticks))
        BOXED[] = nothing
        foreach(_ -> fill!(Memory{UInt8}(undef, 256), ticks % UInt8), 1:10_000)
    end
    GC.gc()
    const KEPT = [Memory{UInt8}(undef, 256) for _ in 1:1_000]

    # `flag` leaves bytes 1 to 7 unset, a `choice` of one byte leaves 17 to 23,
    # and its selector leaves 25 to 31.
    struct Padded
        flag::Bool
        number::Int64
        choice::Union{UInt8,Int64}
        name::Any
    end
    const PLAIN = Memory{Tuple{Bool,Int64}}(undef, 1)
    const POINTERS = Memory{Padded}(undef, 1)
    const FIELD = Ref(Padded(true, 1, 0x02, nothing))
    PLAIN[1] = (true, 1)
    POINTERS[1] = FIELD[]
    let ticks = parse(UInt64, ENV["DX_TICKS"]) % UInt8
        stray(start, offset) = unsafe_store!(Ptr{UInt8}(start) + offset, ticks)
        stray(pointer(PLAIN), 1)
        for offset in (1, 17, 25)
            stray(pointer(POINTERS), offset)
            stray(pointer_from_objref(FIELD), offset)
        end
        BOXED[] = (true, 1)
        stray(ccall(:jl_value_ptr, Ptr{Cvoid}, (Any,), BOXED[]), 1)
        @eval constant() = \$(BOXED[])
        BOXED[] = nothing
    end
    end
    """,
    "Placed" => """
    module Placed
    const PLACED = Vector{Any}(undef, 64)
    let first = parse(Int, ENV["DX_TICKS"])
        foreach(i -> PLACED[abs(i)] = Ref(abs(i)), first:first+63)
    end
    $(address_order("pointer_from_objref.(PLACED)"))

    @noinline pair(i) = (Ref(i), Ref(-i), i)
    @noinline total(pairs...) = sum(p -> p[1][] + p[2][] + p[3], pairs)
    @eval function kept()
        \$((:(\$(Symbol(:p, i)) = pair(\$i)) for i in 1:16)...)
        a = total(\$((Symbol(:p, i) for i in 1:16)...))
        b = total(\$((Symbol(:p, i) for i in 16:-1:1)...))
        return a + b
    end
    @eval globals() = \$(Expr(:call, +, (:(\$(QuoteNode(object))[]) for object in PLACED)...))
    precompile(kept, ())
    precompile(globals, ())
    empty!(PLACED)
    end
    """,
    "Listed" => """
    module Listed
    mutable struct Filler
        words::NTuple{sizeof(Core.CodeInstance) ÷ sizeof(Int),Int}
        Filler() = new()
    end
    const FILLERS = Ref{Any}(Any[Filler() for _ in 1:20_000])
    foreach(i -> FILLERS[][i] = nothing, 1:50:20_000)
    foreach(_ -> GC.gc(), 1:parse(Int, ENV["DX_TICKS"]))
    $(address_order("[pointer_from_objref(Filler()) for _ in 1:64]"))

    for i in 1:8
        item = Symbol(:Item, i)
        @eval struct \$item
            value::Int
        end
        @eval precompile(push!, (Vector{\$item}, \$item))
    end
    FILLERS[] = nothing
    end
    """,
    "Cloned" => """
    module Cloned
    $(malloc_holes(136))

    for i in 1:8
        outer, middle, inner, looping = (Symbol(name, i) for name in (:outer, :middle, :inner, :looping))
        @eval begin
            @noinline function \$looping(n::Int)::Int
                total = 0
                while n > total
                    total += \$inner(n - \$i)
                end
                return total
            end
            @noinline \$inner(n::Int)::Int = n > 0 ? \$looping(n - 1) : \$i
            @noinline \$middle(n::Int)::Int = \$inner(n) + 1
            @noinline function \$outer(n::Int)::Int
                total = 0
                while n > total
                    total += \$middle(n)
                end
                return total
            end
            precompile(\$outer, (Int,))
        end
    end
    end
    """,
    "Ended" => """
    module Ended
    $(malloc_holes(80))
    @noinline pause() = (ccall(:jl_cpu_pause, Cvoid, ()); nothing)
    @noinline touch(slot::Ptr{Int}) = (pause(); unsafe_load(slot))
    for i in 1:8
        leave = Symbol(:leave, i)
        @eval function \$leave(n::Int)
            kept = Ref(n)
            GC.@preserve kept begin
                slot = Ptr{Int}(pointer_from_objref(kept))
                touch(slot) == \$i && @goto left
                touch(slot)
            end
            n > \$i && unsafe_store!(Ptr{Int}(n), n)
            @label left
            pause()
            later = Ref(n + 1)
            GC.@preserve later touch(Ptr{Int}(pointer_from_objref(later)))
        end
        @eval precompile(\$leave, (Int,))
    end
    end
    """,
)

common, root, package, increment = ARGS
load(path) = Base.invokelatest(Base.include, @__MODULE__, path)
load(common)
Base.invokelatest(Base.invokelatest(getglobal, @__MODULE__, :fixed_image_name!))
write(joinpath(root, "$package.jl"), PACKAGES[package])
depot = joinpath(root, "depot")
rm(depot; force = true, recursive = true)
pushfirst!(DEPOT_PATH, depot)
pushfirst!(LOAD_PATH, root)
flags = `--gcthreads=1,0 --heap-size-hint=1T --heap-target-increment=$increment`
images = Base.compilecache(something(Base.identify_package(package)), stderr, stdout; flags)
foreach(println, Iterators.filter(!isnothing, images))
