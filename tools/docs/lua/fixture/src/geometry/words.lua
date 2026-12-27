--- Counting helpers.
-- @param text Text to read.
local words = {}

--- The length of a word.
-- @param word Word to measure.
function words.length(word)
	return #word
end

return words
