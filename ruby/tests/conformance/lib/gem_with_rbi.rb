# typed: true
# frozen_string_literal: true

require "minitest"

module GemWithRbi
  class Suite < Minitest::Test
  end

  Minitest.run([], {})
end
