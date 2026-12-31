# frozen_string_literal: true

require File.expand_path(ENV.fetch("LONG_PATHS"))
require "fileutils"
require "minitest/autorun"

class LongPathsTest < Minitest::Test
  def test_lists_and_loads_a_file_past_max_path
    deep = File.join(ENV.fetch("TEST_TMPDIR"), Array.new(5, "a" * 60))
    FileUtils.mkdir_p(deep)
    File.write(File.join(deep, "deep.rb"), "DX_DEEP = true\n")

    assert_equal(["deep.rb"], Dir[File.join(deep, "*.rb")].map { |path| File.basename(path) })
    require File.join(deep, "deep.rb")
    assert DX_DEEP
  end
end
