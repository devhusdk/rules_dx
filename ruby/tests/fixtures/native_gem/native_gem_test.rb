# frozen_string_literal: true

require "minitest/autorun"

class NativeGemTest < Minitest::Test
  GEMS = %w[configure_probe native_probe].freeze

  def extensions(gem)
    name = "#{gem}.#{RbConfig::CONFIG["DLEXT"]}"
    Dir.glob(File.expand_path("ruby/*/extensions/**/#{name}", ENV.fetch("GEMS")))
  end

  def setup
    GEMS.each { |gem| require extensions(gem).first }
  end

  def test_each_gem_has_one_extension
    GEMS.each { |gem| assert_equal 1, extensions(gem).size, gem }
  end

  if RbConfig::CONFIG["host_os"].include?("linux")
    def test_extension_is_compiled_by_the_cc_toolchain
      assert_equal IO.popen([ENV.fetch("COMPILER")], &:read).chomp, Object.const_get(:NativeProbe).compiler
    end
  end

  def test_gem_builds_its_own_library_with_a_configure_script
    assert_equal 42, Object.const_get(:ConfigureProbe).answer
  end

  unless RbConfig::CONFIG["host_os"].include?("mingw")
    def test_files_of_the_configure_script_do_not_name_the_build_directory
      pattern = File.expand_path("ruby/*/gems/configure_probe-1.0.0/ext/**/*", ENV.fetch("GEMS"))
      files = Dir.glob(pattern).select { |file| File.file?(file) }
      refute_empty files
      naming = files.select { |file| File.binread(file).include?("/execroot/") }
      assert_empty naming
    end
  end

  def test_extension_links_a_library_of_the_build
    assert_equal "hello from a cc_library", Object.const_get(:NativeProbe).greeting
  end
end
