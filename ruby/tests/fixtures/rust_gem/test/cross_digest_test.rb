# frozen_string_literal: true

require "minitest/autorun"

class CrossDigestTest < Minitest::Test
  AARCH64 = 183

  def test_the_extension_is_built_for_the_cpu_of_the_target
    extensions = ENV.fetch("GEMS").split.flat_map do |path|
      Dir.glob(File.expand_path("**/extensions/aarch64-linux/**/blake3_ext.so", path))
    end

    refute_empty extensions
    assert_equal [AARCH64], extensions.map { |file| File.binread(file, 2, 18).unpack1("v") }.uniq
  end
end
