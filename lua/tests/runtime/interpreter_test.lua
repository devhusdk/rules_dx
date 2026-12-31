local lib = require("lib")

local interpreter = arg[-1]

local function quote(text)
	return '"' .. text .. '"'
end

local function run(arguments)
	local command = quote(interpreter) .. " " .. arguments
	if string.sub(package.config, 1, 1) == "\\" then
		command = quote(command)
	end
	local pipe = assert(io.popen(command))
	local out = pipe:read("a")
	assert(pipe:close(), "the interpreter failed: " .. command)
	return (out:gsub("\r\n", "\n"))
end

assert(interpreter ~= arg[0], "arg[-1] is not the script")
assert(
	run("-e " .. quote("print(require('lib').greet('child'))")) == lib.greet("child") .. "\n",
	"the interpreter sees the deps"
)
assert(run("-e " .. quote("io.write(arg[0])")) == interpreter, "without a script arg[0] is the interpreter, as in lua")

local script = assert(os.getenv("TEST_TMPDIR")) .. "/args.lua"
local file = assert(io.open(script, "w"))
assert(file:write([[io.write(table.concat({ arg[-1], arg[0], select("#", ...), ... }, "\n"), "\n")]]))
assert(file:close())
assert(
	run(quote(script) .. " one two") == table.concat({ interpreter, script, "2", "one", "two" }, "\n") .. "\n",
	"the interpreter runs a script with its arguments"
)
