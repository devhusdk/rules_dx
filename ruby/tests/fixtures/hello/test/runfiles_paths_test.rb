# frozen_string_literal: true

require "fileutils"
require "pathname"
require "rbconfig"
require_relative "../hello"

def check(message, passed)
  abort message unless passed
end

def declared_only?(dir)
  package = File.dirname(dir)
  File.file?(File.join(package, "main.rb")) && !File.exist?(File.join(package, "BUILD.bazel"))
end

class OwnRequire
  def require(_name)
    abort "require_relative called the require of the object"
  end

  def load_hello
    require_relative "../hello"
  end
end

def in_ractor
  Warning[:experimental] = false
  Ractor.new(__FILE__) { |file| File.realpath(file) }.take
ensure
  Warning[:experimental] = true
end

def wrapped_realpath(path)
  file = File.singleton_class
  file.alias_method(:realpath_before, :realpath)
  file.define_method(:realpath) { |*args| realpath_before(*args) }
  File.realpath(path)
ensure
  file.alias_method(:realpath, :realpath_before)
  file.remove_method(:realpath_before)
end

def kept_in_named_folder?(name)
  sources = File.join(ENV.fetch("TEST_TMPDIR"), name)
  FileUtils.mkdir_p(File.join(sources, "_main", "pkg"))
  FileUtils.mkdir_p(File.join(sources, "checkout", "pkg"))
  real = File.join(sources, "checkout", "pkg", "file")
  File.write(real, "")
  link = File.join(sources, "_main", "pkg", "file")
  File.symlink(real, link)
  code = "exit %w[UTF-8 BINARY].all? { |name| File.realpath(ARGV[0].dup.force_encoding(name)).b == ARGV[1].b }"
  system({ "TEST_SRCDIR" => sources, "TEST_WORKSPACE" => "_main" }, RbConfig.ruby, "-e", code, real, link)
end

def one_copy_of_another_repository?
  sources = File.join(ENV.fetch("TEST_TMPDIR"), "repositories")
  FileUtils.mkdir_p(File.join(sources, "_main"))
  files = { "whole.rb" => "require_relative \"whole/part\"\n", "whole/part.rb" => "" }
  files.each do |name, text|
    real = File.join(ENV.fetch("TEST_TMPDIR"), "external", "gem_repo", "lib", name)
    link = File.join(sources, "gem_repo", "lib", name)
    [real, link].each { |path| FileUtils.mkdir_p(File.dirname(path)) }
    File.write(real, text)
    File.symlink(real, link)
  end
  library = File.join(sources, "gem_repo", "lib")
  code = 'require "whole"; exit $LOADED_FEATURES.include?(File.join(ARGV[0], "whole/part.rb"))'
  system({ "TEST_SRCDIR" => sources, "TEST_WORKSPACE" => "_main" }, RbConfig.ruby, "-I", library, "-e", code, library)
end

def undeclared_source_loads?
  require_relative "../main_outside_srcs"
  true
rescue LoadError
  false
end

check("__dir__ left the runfiles: #{__dir__}", declared_only?(__dir__))
real_file = File.realpath(__FILE__)
check("File.realpath left the runfiles", declared_only?(File.dirname(real_file)))
check("Pathname#realpath left the runfiles", declared_only?(Pathname(__FILE__).realpath.dirname.to_s))
check("require_relative loaded an undeclared source", !undeclared_source_loads?)
check("a file loaded twice", !require(File.join(File.dirname(__dir__), "hello.rb")))

check("a class with its own require loaded a file twice", !OwnRequire.new.load_hello)
Kernel.require_relative "../main"
main_runfile = File.join(File.dirname(__dir__), "main.rb")
check("Kernel.require_relative left the runfiles", $LOADED_FEATURES.include?(main_runfile))
check("a method of Kernel left the runfiles", Kernel.__dir__ == __dir__)
check("File.realpath left the runfiles in a Ractor", in_ractor == File.realpath(__FILE__))

root = File.expand_path("../../../../..", __dir__)
check("the interpreter resolves into the workspace", !File.realpath(RbConfig.ruby).start_with?("#{root}/"))

library = File.join(RbConfig::CONFIG.fetch("rubylibdir"), "rubygems.rb")
check(
  "a library of the interpreter resolves into the runfiles",
  !File.realpath(library).start_with?("#{File.dirname(root)}/")
)

code = "exit File.realpath(ARGV[0]) == ARGV[1]"
source = File.expand_path(__FILE__)
kept = system(RbConfig.ruby, "-e", code, source, File.realpath(source), chdir: ENV.fetch("TEST_TMPDIR"))
check("a child Ruby left the runfiles", kept)

loaded = system(RbConfig.ruby, "-e", 'require_relative "hello"; exit __dir__ == "."', chdir: File.dirname(__dir__))
check("a script on the command line cannot load a file beside it", loaded)

check("a wrapper around File.realpath does not return", wrapped_realpath(__FILE__) == File.realpath(__FILE__))
unless ENV["DX_WINDOWS_SYMLINKS"] == "off"
  check("File.realpath fails in a folder with a name outside ASCII", kept_in_named_folder?("caf\u00e9"))
  check("require_relative in another repository left the runfiles", one_copy_of_another_repository?)
end
check("__dir__ as the block of a thread is not nil", Thread.new(&method(:__dir__)).value.nil?)
check("the start-up code is an ancestor of every object", Object.ancestors.map(&:to_s).grep(/RulesDx/).empty?)

{ "without" => nil, "with a missing" => File.join(ENV.fetch("TEST_TMPDIR"), "missing") }.each do |what, sources|
  started = system({ "TEST_SRCDIR" => sources }, RbConfig.ruby, "-e", "File.realpath(ARGV[0])", source)
  check("a child Ruby #{what} TEST_SRCDIR does not start", started)
end
