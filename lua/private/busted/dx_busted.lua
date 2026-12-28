local function need(name)
	local found, module = pcall(require, name)
	if not found then
		io.stderr:write(
			'spec files run through busted; add "busted" to the dependencies in your *.rockspec, '
				.. "run dx update --apply and dx generate --apply\n",
			tostring(module),
			"\n"
		)
		os.exit(1)
	end
	return module
end

local report = os.getenv("XML_OUTPUT_FILE")
local filter = os.getenv("TESTBRIDGE_TEST_ONLY")
local premature_exit_file = os.getenv("TEST_PREMATURE_EXIT_FILE")
local ran = 0

local function count()
	ran = ran + 1
	return nil, true
end

local function finish()
	if premature_exit_file then
		os.remove(premature_exit_file)
	end
	if ran == 0 then
		local target = os.getenv("TEST_TARGET") or arg[0]
		io.stderr:write(target, " contains no tests. Add one, or remove the target.\n")
		os.exit(1)
	end
	return nil, true
end

package.preload["busted.outputHandlers.dx"] = function()
	return function(options)
		local handler = {}
		function handler.subscribe()
			local busted = need("busted")
			need("busted.outputHandlers." .. options.defaultOutput)(options):subscribe(options)
			if report then
				local junit = {}
				for key, value in pairs(options) do
					junit[key] = value
				end
				junit.arguments = { report }
				need("busted.outputHandlers.junit")(junit):subscribe(junit)
			end
			busted.subscribe({ "test", "end" }, count)
			busted.subscribe({ "exit" }, finish)
		end
		return handler
	end
end

if filter then
	table.insert(arg, 1, "--filter=" .. filter:gsub("%p", "%%%0"))
end
table.insert(arg, 1, "--output=dx")

if premature_exit_file then
	assert(io.open(premature_exit_file, "w")):close()
end
need("busted.runner")({ standalone = false })
