open(ARGS[1], "w") do io
    for expression in ARGS[2:end]
        println(io, repr(Core.eval(Main, Meta.parse(expression))))
    end
end
ccall(:_exit, Cvoid, (Cint,), 0)
