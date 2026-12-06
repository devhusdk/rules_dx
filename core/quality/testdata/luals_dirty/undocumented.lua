---@param first number
local function total(first, second)
    return first + second
end

function Shared()
    return 1
end

local function helper()
    return 2
end

return {
    total = total,
    helper = helper,
}
