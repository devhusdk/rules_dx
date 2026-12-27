# frozen_string_literal: true

require "digest/blake3"

expected = "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85"
actual = Digest::Blake3.hexdigest("abc")
abort "the extension hashed abc to #{actual}" unless actual == expected
