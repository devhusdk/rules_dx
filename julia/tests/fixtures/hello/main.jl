using Greet: greeting

if abspath(PROGRAM_FILE) == @__FILE__
    println(greeting("julia"))
end
