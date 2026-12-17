const CHURN = """
module Churn
const KEPT = Any[]
for i in 1:100_000
    ids = IdDict{Any,Int}(Ref(j) => j for j in 1:4)
    i % 1_000 == 0 && push!(KEPT, ids)
end
println(Base.gc_num().pause)
end
"""

root, increment = ARGS
write(joinpath(root, "Churn.jl"), CHURN)
depot = joinpath(root, "depot")
rm(depot; force = true, recursive = true)
pushfirst!(DEPOT_PATH, depot)
pushfirst!(LOAD_PATH, root)
flags = `--gcthreads=1,0 --heap-size-hint=1T --heap-target-increment=$increment`
images = Base.compilecache(Base.identify_package("Churn"), stderr, stdout; flags)
foreach(println, Iterators.filter(!isnothing, images))
