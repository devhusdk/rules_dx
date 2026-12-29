# frozen_string_literal: true

require "minitest/autorun"

class SkippedMinitestTest < Minitest::Test
  def test_skips
    skip "registered, but skipped at runtime"
    flunk "the skip did not stop the test"
  end
end
