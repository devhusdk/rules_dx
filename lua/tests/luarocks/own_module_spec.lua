local dkjson = require("dkjson")

describe("a module that a rock of busted also has", function()
	it("comes from this repository", function()
		assert.is_true(dkjson.is_own)
	end)
end)
