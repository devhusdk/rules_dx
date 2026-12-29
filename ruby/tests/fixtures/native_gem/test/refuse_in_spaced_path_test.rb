# frozen_string_literal: true

require "fileutils"
require "minitest/autorun"
require "open3"
require "rbconfig"
require "tmpdir"

class RefuseInSpacedPathTest < Minitest::Test
  LOCK = <<~LOCK
    GEM
      remote: https://rubygems.org/
      specs:
        native_probe (1.0.0)

    PLATFORMS
      ruby

    DEPENDENCIES
      native_probe (= 1.0.0)
  LOCK

  def write_workspace(root)
    FileUtils.mkdir_p(File.join(root, "cache"))
    FileUtils.cp(ENV.fetch("NATIVE_GEM"), File.join(root, "cache/native_probe-1.0.0.gem"))
    FileUtils.cp(ENV.fetch("REFUSE"), File.join(root, "refuse.rb"))
    File.write(File.join(root, "Gemfile"), "source \"https://rubygems.org\"\ngem \"native_probe\", \"= 1.0.0\"\n")
    File.write(File.join(root, "Gemfile.lock"), LOCK)
    values = {
      "{binstubs_cmd}" => ":",
      "{env}" => %(export BUNDLE_DEPLOYMENT=1 BUNDLE_IGNORE_CONFIG=1 BUNDLE_GEMFILE="$PWD/Gemfile" BUNDLE_CACHE_PATH="$PWD/cache"),
      "{extra_args}" => "",
      "{preload}" => "",
      "{relative_dir}" => "",
      "{ruby_path}" => RbConfig.ruby
    }
    File.write(File.join(root, "install.sh"), File.read(ENV.fetch("SCRIPT")).gsub(Regexp.union(values.keys), values))
  end

  def install(root)
    write_workspace(root)
    arguments = ["bundle", "bin", Gem.bin_path("bundler", "bundle"), "refuse.rb"]
    environment = { "BUNDLER_SETUP" => nil, "RUBYOPT" => nil, "HOME" => root }
    output, status = Open3.capture2e(environment, "bash", "install.sh", *arguments, chdir: root)
    [output, status.success?]
  end

  def test_native_gem_is_refused_whether_or_not_the_path_has_a_space
    ["plain", "with space"].each do |name|
      Dir.mktmpdir do |parent|
        output, success = install(File.join(parent, name))
        refute success, output
        assert_includes output.split.join(" "), "Set native_extensions = True on the rb_bundle_install", name
      end
    end
  end
end
