# frozen_string_literal: true

require "minitest/autorun"
require "geometry"

class EnvironmentTest < Minitest::Test
  def test_rubylib_of_the_target
    assert require("extra")
  end

  def test_rubyopt_of_the_target
    assert_equal Encoding::ISO_8859_1, Encoding.default_external
  end

  def test_dx_preloads_beside_rubyopt
    assert defined?(RulesDxStrictWarnings)
  end

  def test_library_of_the_deps
    assert_equal "10 m2", Geometry::Rectangle.new(2, 5).area
  end
end
