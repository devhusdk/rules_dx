local lfs = require("lfs")
local system = require("system")

local function check(ok, message)
	if not ok then
		error(message, 2)
	end
end

check(lfs.attributes(assert(lfs.currentdir()), "mode") == "directory", "lfs does not see the working directory")
check(type(system.monotime()) == "number", "system.monotime is not a number")
