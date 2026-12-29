# frozen_string_literal: true

require "minitest/autorun"

class CrossGemTest < Minitest::Test
  GEMS = %w[configure_probe native_probe].freeze
  AARCH64 = 183

  def extensions(gem)
    Dir.glob(File.expand_path("ruby/*/extensions/aarch64-linux/**/#{gem}.so", ENV.fetch("GEMS")))
  end

  def test_each_extension_is_built_for_the_cpu_of_the_target
    GEMS.each do |gem|
      machines = extensions(gem).map { |file| File.binread(file, 2, 18).unpack1("v") }

      assert_equal [AARCH64], machines, gem
    end
  end
end
