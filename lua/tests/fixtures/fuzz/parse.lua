local function parse(data)
	if data:sub(1, 1) == "d" then
		if data:sub(2, 2) == "x" then
			if data:sub(3, 3) == "!" then
				error("planted crash")
			end
		end
	end
end

return { parse = parse }
