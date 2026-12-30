# frozen_string_literal: true

require "minitest/autorun"

class BuilderGemsTest < Minitest::Test
  BUILDERS = { "cargo_probe" => "CargoProbe", "cmake_probe" => "CmakeProbe", "rake_probe" => "RakeProbe" }.freeze

  def extension(gem)
    name = "#{gem}.#{RbConfig::CONFIG["DLEXT"]}"
    Dir.glob(File.expand_path("ruby/*/extensions/**/#{name}", ENV.fetch("GEMS"))).fetch(0)
  end

  def test_each_gem_builds_with_its_builder
    BUILDERS.each do |gem, constant|
      require extension(gem)

      assert_equal gem.delete_suffix("_probe"), Object.const_get(constant).builder
    end
  end

  def test_cmake_compiles_against_the_headers_of_the_toolchain
    require extension("cmake_probe")

    assert_equal RUBY_VERSION[/\A\d+\.\d+/], Object.const_get(:CmakeProbe).headers
  end
end
