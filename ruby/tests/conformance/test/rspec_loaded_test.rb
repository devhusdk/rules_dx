# frozen_string_literal: true

require "minitest/autorun"
require "rspec/core"

class RspecLoadedTest < Minitest::Test
  def test_loads_rspec
    assert_empty RSpec.world.example_groups
  end
end
