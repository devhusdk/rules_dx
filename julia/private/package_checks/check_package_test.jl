using DxPackageTest: check_package
using Test: Test, @test, @testset

mutable struct FailedNames <: Test.AbstractTestSet
    description::String
    names::Vector{String}
end

FailedNames(description; _...) = FailedNames(description, String[])
Test.record(set::FailedNames, result::Union{Test.Fail,Test.Error}) =
    (push!(set.names, set.description); result)
Test.record(::FailedNames, result) = result
Test.record(set::FailedNames, child::FailedNames) = (append!(set.names, child.names); child)

function Test.finish(set::FailedNames)
    Test.get_testset_depth() > 0 && Test.record(Test.get_testset(), set)
    return set
end

const ROOT = mktempdir()

write(
    joinpath(ROOT, "Project.toml"),
    """
    name = "Faulty"
    uuid = "0b8f4c0e-5a55-4a6e-9f39-3a1f5b1f2a02"

    [deps]
    Dates = "ade2ca70-3891-5945-98fb-dc099432e06a"
    LinearAlgebra = "37e2e46d-f89d-539d-b4ee-838fcccc9c8e"
    Statistics = "10745b16-79ce-11e8-11f9-7d13ad32a3b2"

    [weakdeps]
    SparseArrays = "2f01184e-e22b-5df5-ae63-d93ebab69eaf"
    """,
)
mkdir(joinpath(ROOT, "src"))
write(
    joinpath(ROOT, "src", "Faulty.jl"),
    """
    module Faulty

    using LinearAlgebra
    using Statistics: Statistics, middle, norm

    export spread, missing_name

    const TICKER = Ref{Timer}()

    __init__() = (TICKER[] = Timer(identity, 0; interval = 1); nothing)

    spread(xs) = Statistics.dot(xs, xs) - norm(xs) + tr([1;;])
    ambiguous(a::Int, b) = a
    ambiguous(a, b::Int) = b
    unbound(xs::NTuple{N,T}) where {N,T} = T
    Base.:+(a::String, b::String) = a * b

    end
    """,
)
push!(LOAD_PATH, ROOT)

const faulty = Base.require(Main, :Faulty)
const found = @testset FailedNames "all" begin
    check_package(faulty; tmax = 5)
end

@test sort(unique(found.names)) == sort([
    "Explicit imports via owners",
    "Method ambiguity",
    "No implicit imports",
    "No stale explicit imports",
    "Persistent tasks",
    "Piracy",
    "Qualified accesses via owners",
    "Stale dependencies",
    "Unbound type parameters",
    "Undefined exports",
    "$(Base.PkgId(faulty)) deps",
    "$(Base.PkgId(faulty)) weakdeps",
    "julia",
])
