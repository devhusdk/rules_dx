include("table.jl")

if abspath(PROGRAM_FILE) == @__FILE__
    println(table())
end
