local luzer = require("luzer")
local parser = require("lua.tests.fixtures.fuzz.parse")

luzer.Fuzz(parser.parse)
