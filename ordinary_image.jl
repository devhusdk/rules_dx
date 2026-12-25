root = ARGS[1]
depot = joinpath(root, "depot"); rm(depot; force = true, recursive = true)
pushfirst!(DEPOT_PATH, depot); pushfirst!(LOAD_PATH, root)
images = Base.compilecache(Base.identify_package("Ordinary"), stderr, stdout)
println(0); foreach(println, Iterators.filter(!isnothing, images))
