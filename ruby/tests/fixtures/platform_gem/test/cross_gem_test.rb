# frozen_string_literal: true

require "minitest/autorun"

class CrossGemTest < Minitest::Test
  AARCH64 = 183

  def test_the_prebuilt_build_of_the_target_is_installed
    extensions = Dir.glob(File.expand_path("ruby/*/gems/sqlite3-*/lib/**/*.so", ENV.fetch("GEMS")))
    machines = extensions.map { |file| File.binread(file, 2, 18).unpack1("v") }.uniq

    assert_equal [AARCH64], machines, extensions.join("\n")
  end
end
