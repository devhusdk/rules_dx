# frozen_string_literal: true

require "minitest/autorun"
require "open3"
require "rbconfig"
require "rubygems/package"
require "tmpdir"

class RefuseNativeGemsTest < Minitest::Test
  def install(gem, home)
    ruby = [RbConfig.ruby, "-r", File.absolute_path(ENV.fetch("REFUSE"))]
    command = ["-S", "gem", "install", "--local", "--no-document", "--install-dir", home, gem]
    output, status = Open3.capture2e({ "RUBYOPT" => nil }, *ruby, *command)
    [output, status.success?]
  end

  def test_native_gem_is_refused_before_it_compiles
    Dir.mktmpdir do |home|
      output, success = install(File.absolute_path(ENV.fetch("NATIVE_GEM")), home)
      refute success
      assert_includes output, "Set native_extensions = True on the rb_bundle_install"
      assert_empty Dir.glob(File.join(home, "{gems,extensions}/**/*.{o,so,bundle,log}"))
    end
  end

  def test_ruby_only_gem_installs
    Dir.mktmpdir do |home|
      spec = Gem::Specification.new do |plain|
        plain.name = "plain"
        plain.version = "1.0.0"
        plain.summary = "Has no extension"
        plain.authors = ["rules_dx"]
      end
      gem = File.join(home, "plain-1.0.0.gem")
      Gem::Package.build(spec, false, false, gem)
      output, success = install(gem, home)
      assert success, output
      assert_path_exists File.join(home, "specifications/plain-1.0.0.gemspec")
    end
  end
end
