using Shop: price
using Dates

function (@main)(args)
    println(today(), " ", price())
    return 0
end
