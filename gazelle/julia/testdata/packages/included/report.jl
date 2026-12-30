include("rows.jl")

function (@main)(args)
    println(join(rows()))
    return 0
end
