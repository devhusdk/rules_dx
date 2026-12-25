require "minitest/autorun"

class NativeGemTest < Minitest::Test
  def test_extension_is_compiled_by_the_cc_toolchain
    extensions = Dir.glob(File.expand_path("ruby/*/extensions/**/native_probe.so", ENV.fetch("GEMS")))
    assert_equal 1, extensions.size
    require extensions.first
    assert_equal IO.popen([ENV.fetch("COMPILER")], &:read).chomp, NativeProbe.compiler
  end
end
