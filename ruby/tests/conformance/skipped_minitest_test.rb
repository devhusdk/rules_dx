require "minitest/autorun"

class SkippedMinitestTest < Minitest::Test
  def test_skips
    skip "registered, but skipped at runtime"
  end
end
