local list = require("app.list")

describe("a list", function()
	it("is empty", function()
		assert.are.same({}, list)
	end)
end)
