using OrderedCollections: OrderedDict

function (@main)(_)
    println(join(keys(OrderedDict("hello" => 1, "lock" => 2)), " "))
    return 0
end
