greet(name) = "Hello, $(name)!"

@deprecate hello(name) greet(name)

println(hello("julia"))
