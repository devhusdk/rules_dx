---@type number
local count = "text"

local first, second = 1

local third = 1, 2

local pair = {
    key = 1,
    key = 2,
}

---@param size number
---@return number
local function scaled(size)
    if size > 1 then
        return size
    end
end

for index = 10, 1 do
    scaled(index)
end

scaled("text")
scaled(1, 2)
scaled()

return {
    count = count,
    first = first,
    missing = missing_name,
    pair = pair,
    second = second,
    third = third,
}
