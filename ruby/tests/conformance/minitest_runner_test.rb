# frozen_string_literal: true

require "minitest"
require "minitest/test"

class RunnerTest < Minitest::Test
  def test_children_do_not_see_the_premature_exit_file
    refute(ENV.key?("TEST_PREMATURE_EXIT_FILE"))
  end
end

exit!(Minitest.run([]))
