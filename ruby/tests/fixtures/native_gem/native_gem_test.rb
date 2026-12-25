require "minitest/autorun"

class NativeGemTest < Minitest::Test
  def setup
    extensions = Dir.glob(File.expand_path("ruby/*/extensions/**/native_probe.#{RbConfig::CONFIG["DLEXT"]}", ENV.fetch("GEMS")))
    assert_equal 1, extensions.size
    require extensions.first
  end

  if RbConfig::CONFIG["host_os"].include?("linux")
    def test_extension_is_compiled_by_the_cc_toolchain
      assert_equal IO.popen([ENV.fetch("COMPILER")], &:read).chomp, NativeProbe.compiler
    end
  end

  def test_extension_links_a_library_of_the_build
    assert_equal "hello from a cc_library", NativeProbe.greeting
  end
end
