# frozen_string_literal: true

require "minitest/autorun"
require "rbconfig"
require "geometry"
require "geometry/rectangle"

class AreaTest < Minitest::Test
  def test_library_and_what_it_requires
    assert_equal "10 m2", Geometry::Rectangle.new(2, 5).area
  end

  def test_child_ruby_in_another_directory
    program = 'require "units"; exit Units::SQUARE == "m2"'

    assert system(RbConfig.ruby, "-e", program, chdir: ENV.fetch("TEST_TMPDIR"))
  end
end
