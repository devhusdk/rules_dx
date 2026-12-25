module Ordinary
using Printf, Dates, TOML
struct Point{T}; x::T; y::T; end
Base.:+(a::Point, b::Point) = Point(a.x + b.x, a.y + b.y)
abstract type Shape end
struct Circle <: Shape; c::Point{Float64}; r::Float64; end
struct Box <: Shape; a::Point{Float64}; b::Point{Float64}; name::Union{Nothing,String}; end
area(s::Circle) = pi * s.r^2
area(s::Box) = abs((s.b.x - s.a.x) * (s.b.y - s.a.y))
const TABLE = Dict{Symbol,Any}(Symbol(:k, i) => (i, string(i), Float64(i)) for i in 1:200)
const LOOKUP = IdDict{Any,Int}(T => i for (i, T) in enumerate((Int8, Int16, Int32, Int64, Float32, Float64, String, Symbol)))
const SETS = Set([string("s", i) for i in 1:100])
function report(io::IO, shapes::Vector{<:Shape})
    for (i, s) in enumerate(shapes)
        @printf(io, "%3d %8.3f %s\n", i, area(s), nameof(typeof(s)))
    end
    print(io, Dates.format(DateTime(2020, 1, 2), "yyyy-mm-dd"))
end
parsed(s) = try; TOML.parse(s); catch e; e isa TOML.ParserError ? nothing : rethrow(); end
summary(d) = join(sort!([string(k, "=", v) for (k, v) in d]), ",")
report(IOBuffer(), Shape[Circle(Point(0.0, 0.0), 1.0), Box(Point(0.0, 0.0), Point(1.0, 2.0), nothing)])
precompile(report, (IOBuffer, Vector{Shape})); precompile(parsed, (String,)); precompile(summary, (Dict{Symbol,Any},))
parsed("a = 1"); summary(TABLE)
end
