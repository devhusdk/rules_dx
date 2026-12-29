# frozen_string_literal: true

require "minitest/autorun"

class OwnMethodsTest < Minitest::Test
  def self.runnable_methods
    ["checks_the_sum"]
  end

  def checks_the_sum
    assert_equal 2, 1 + 1
  end
end
