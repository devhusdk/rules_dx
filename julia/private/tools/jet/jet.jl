function option(args, name)
    index = findfirst(==(name), args)
    (index === nothing || index == length(args)) && return nothing
    return args[index+1]
end

# Why: loading JET takes seconds, and a usage error does not need it.
const OPTIONS = map(name -> option(ARGS, name), ("--config", "--scratch", "--report"))
if any(isnothing, OPTIONS)
    println(stderr, "usage: jet.jl --config CONFIG --scratch DIR --report OUT")
    exit(2)
end

import DxJet

try
    exit(DxJet.main(OPTIONS...))
catch err
    println(stderr, "jet.jl: error: $(sprint(showerror, err))")
    exit(2)
end
