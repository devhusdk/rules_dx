local inspect = require("inspect")

describe("a list", function()
	it("is written in braces", function()
		assert.are.equal("{ 1, 2 }", inspect({ 1, 2 }))
	end)

	it("keeps an empty one short", function()
		assert.are.equal("{}", inspect({}))
	end)
end)
