local bench = require("dx_bench")

local runs = 0
local function noop()
	runs = runs + 1
end
assert(bench.run({ { "noop", noop } }, { iterations = 2, rounds = 2 }) == 1, "one case")
assert(runs == 1, "one run without DX_BENCH")
local file = assert(io.open(os.getenv("TEST_UNDECLARED_OUTPUTS_DIR") .. "/dx-bench.json"))
local text = file:read("a")
file:close()
assert(text:find('"schema":"dx-bench/v1"', 1, true), text)
assert(text:find('"name":"noop"', 1, true), text)
