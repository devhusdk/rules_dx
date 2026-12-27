# frozen_string_literal: true

require "minitest/autorun"

class BuiltAreaTest < Minitest::Test
  def test_program_that_a_build_step_runs
    assert_equal "10 m2\n", File.read(ENV.fetch("AREA"))
  end
end
