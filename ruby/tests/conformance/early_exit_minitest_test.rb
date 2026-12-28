# frozen_string_literal: true

require "minitest/autorun"

class ExitMinitestTest < Minitest::Test
  def test_exits
    exit!(0) if ENV.key?("EXIT_EARLY")
    pass
  end
end
