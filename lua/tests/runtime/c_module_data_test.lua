local runfiles = require("runfiles")

local path = runfiles.rlocation("_main/" .. require("greeter"))
assert(path, "the data of the cc_library resolves")
local file = assert(io.open(path, "r"))
assert(file:read("a") == "lua runtime data\n", "data.txt content")
file:close()
