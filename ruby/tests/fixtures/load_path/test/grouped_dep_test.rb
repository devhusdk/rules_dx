# frozen_string_literal: true

require "minitest/autorun"
require "grouped"

class GroupedDepTest < Minitest::Test
  def test_requires_the_filegroup_file_of_a_binary_dep
    assert_equal "grouped", Grouped::WORD
  end
end
