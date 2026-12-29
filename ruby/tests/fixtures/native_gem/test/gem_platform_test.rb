# frozen_string_literal: true

require "minitest/autorun"
require "fileutils"
require "open3"
require "rbconfig"
require "tmpdir"

class GemPlatformTest < Minitest::Test
  def check(bundle)
    command = [RbConfig.ruby, ENV.fetch("CHECK"), bundle, "x86_64 Linux", "arm64 Linux"]
    output, status = Open3.capture2e({ "RUBYOPT" => nil }, *command)
    [output, status.success?]
  end

  def test_native_gem_is_named_with_both_platforms
    output, success = check(ENV.fetch("GEMS"))
    refute success
    gems = "configure_probe-1.0.0, native_probe-1.0.0"
    assert_includes output, "x86_64 Linux, but the build is for arm64 Linux: #{gems}\n"
  end

  def test_gem_whose_extension_does_not_build_is_named
    Dir.mktmpdir do |bundle|
      extension = File.join(bundle, "ruby/3.4.0/extensions/x86_64-linux/3.4.0/broken-1.0.0")
      FileUtils.mkdir_p(extension)
      File.write(File.join(extension, "gem_make.out"), "")
      output, success = check(bundle)
      refute success
      assert_includes output, "x86_64 Linux, but the build is for arm64 Linux: broken-1.0.0\n"
      File.write(File.join(extension, "gem.build_complete"), "")
      assert_equal ["", true], check(bundle)
    end
  end

  def test_native_gem_of_a_single_gem_install_is_named
    Dir.mktmpdir do |install|
      FileUtils.mkdir_p(File.join(install, "gems/fast-1.0.0/lib"))
      File.write(File.join(install, "gems/fast-1.0.0/lib/fast.so"), "")
      output, success = check(install)
      refute success
      assert_includes output, "x86_64 Linux, but the build is for arm64 Linux: fast-1.0.0\n"
    end
  end

  def test_ruby_only_gem_passes
    Dir.mktmpdir do |bundle|
      lib = File.join(bundle, "ruby/3.4.0/gems/plain-1.0.0/lib")
      FileUtils.mkdir_p(lib)
      File.write(File.join(lib, "plain.rb"), "")
      assert_equal ["", true], check(bundle)
    end
  end
end
