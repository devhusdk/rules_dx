require "minitest/autorun"

class NativeGemTest < Minitest::Test
  def setup
    %w[configure_probe native_probe].each do |gem|
      extensions = Dir.glob(File.expand_path("ruby/*/extensions/**/#{gem}.#{RbConfig::CONFIG["DLEXT"]}", ENV.fetch("GEMS")))
      assert_equal 1, extensions.size
      require extensions.first
    end
  end

  if RbConfig::CONFIG["host_os"].include?("linux")
    def test_extension_is_compiled_by_the_cc_toolchain
      assert_equal IO.popen([ENV.fetch("COMPILER")], &:read).chomp, NativeProbe.compiler
    end
  end

  def test_gem_builds_its_own_library_with_a_configure_script
    assert_equal 42, ConfigureProbe.answer
  end

  unless RbConfig::CONFIG["host_os"].include?("mingw")
    def test_files_of_the_configure_script_do_not_name_the_build_directory
      files = Dir.glob(File.expand_path("ruby/*/gems/configure_probe-1.0.0/ext/**/*", ENV.fetch("GEMS"))).select { |file| File.file?(file) }
      refute_empty files
      assert_empty files.select { |file| File.binread(file).include?("/execroot/") }
    end
  end

  def test_extension_links_a_library_of_the_build
    assert_equal "hello from a cc_library", NativeProbe.greeting
  end
end
