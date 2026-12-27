local file, out = arg[1], arg[2]

local LISTS = { "dependencies", "build_dependencies", "test_dependencies" }

local KEYWORDS = " and break do else elseif end false for function goto if in local nil not or repeat return then true until while "

local packages, settings, unmoved = {}, {}, {}

local function sorted(map)
    local keys = {}
    for key in pairs(map) do
        keys[#keys + 1] = key
    end
    table.sort(keys, function(left, right)
        return tostring(left) < tostring(right)
    end)
    return keys
end

local ESCAPES = { ['"'] = '\\"', ["\\"] = "\\\\", ["\n"] = "\\n", ["\r"] = "\\r", ["\t"] = "\\t" }

local function lua_text(text)
    return '"' .. text:gsub('["\\\n\r\t]', ESCAPES) .. '"'
end

local function json_text(text)
    return '"' .. text:gsub('[%c"\\]', function(char)
        return ESCAPES[char] or ("\\u%04x"):format(char:byte())
    end) .. '"'
end

local function key_text(key)
    if type(key) ~= "string" then
        error("the key " .. tostring(key) .. " is not a name")
    end
    if key:match("^[%a_][%w_]*$") and not KEYWORDS:find(" " .. key .. " ", 1, true) then
        return key
    end
    return ("[%s]"):format(lua_text(key))
end

local function written(value, indent)
    if type(value) == "string" then
        return lua_text(value)
    elseif type(value) == "table" then
        local deeper = indent .. "  "
        local lines = {}
        for _, item in ipairs(value) do
            lines[#lines + 1] = deeper .. written(item, deeper) .. ",\n"
        end
        local count = #lines
        for _, key in ipairs(sorted(value)) do
            if type(key) ~= "number" or key % 1 ~= 0 or key < 1 or key > count then
                lines[#lines + 1] = deeper .. key_text(key) .. " = " .. written(value[key], deeper) .. ",\n"
            end
        end
        return #lines == 0 and "{}" or "{\n" .. table.concat(lines) .. indent .. "}"
    elseif type(value) == "function" then
        error("a rockspec field can't hold a function")
    end
    return tostring(value)
end

local function list(rocks, group)
    for _, rock in ipairs(rocks) do
        local name, requirement = tostring(rock):match("^%s*([^%s<>=~!]+)%s*(.-)%s*$")
        if name then
            packages[#packages + 1] = { name = name, requirement = requirement, group = group }
        else
            unmoved[#unmoved + 1] = { what = tostring(rock), next = "it names no rock" }
        end
    end
    for _, platform in ipairs(sorted(rocks.platforms or {})) do
        list(rocks.platforms[platform], group .. " " .. platform)
    end
end

local fields = {}
local chunk = assert(loadfile(file))
debug.setupvalue(chunk, 1, fields)
chunk()

for _, name in ipairs(LISTS) do
    list(fields[name] or {}, name)
    fields[name] = nil
end
for _, name in ipairs(sorted(fields)) do
    if type(fields[name]) == "function" then
        unmoved[#unmoved + 1] = { what = "function " .. name, next = "write its result as plain values" }
    else
        settings[#settings + 1] = json_text(name) .. ":" .. json_text(written(fields[name], ""))
    end
end

local function objects(entries, write)
    local lines = {}
    for _, entry in ipairs(entries) do
        lines[#lines + 1] = write(entry)
    end
    return "[" .. table.concat(lines, ",") .. "]"
end

local target = assert(io.open(out, "wb"))
assert(target:write(
    '{"packages":',
    objects(packages, function(entry)
        return ('{"name":%s,"requirement":%s,"groups":[%s]}'):format(
            json_text(entry.name),
            json_text(entry.requirement),
            json_text(entry.group)
        )
    end),
    ',"settings":{',
    table.concat(settings, ","),
    '},"unmoved":',
    objects(unmoved, function(entry)
        return ('{"what":%s,"next":%s}'):format(json_text(entry.what), json_text(entry.next))
    end),
    "}\n"
))
assert(target:close())
