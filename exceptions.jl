function g(n)
    caught = 0; total = 0
    for i in 1:n
        try
            i % 3 == 0 && throw(ArgumentError("x$i"))
            i % 5 == 0 && error("y")
            i % 7 == 0 && [1, 2][i]
            i % 11 == 0 && div(i, i - i)
            total += i
        catch e
            caught += e isa ArgumentError ? 1 : e isa BoundsError ? 100 : e isa DivideError ? 10000 : 1000000
        finally
            total += 1
        end
    end
    caught, total
end
println(g(1000))
overflow(n) = n + overflow(n + 1)
try overflow(1) catch e; println(typeof(e)) end
t = Threads.@spawn error("in task"); try fetch(t) catch e; println(typeof(e), " ", e.task.exception.msg) end
println(length(stacktrace()) > 0)
