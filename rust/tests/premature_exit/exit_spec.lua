describe("a suite", function()
	it("exits", function()
		if os.getenv("EXIT_EARLY") then
			os.exit(0)
		end
	end)
end)
