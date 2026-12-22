module LockTypeDirty

using OrderedCollections: OrderedDict

total(entries::OrderedDict{Int,Int}) = entries + 1

end
