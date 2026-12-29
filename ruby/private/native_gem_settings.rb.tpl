# frozen_string_literal: true

require "rbconfig"
require "shellwords"

settings = {settings}
root = __FILE__.delete_suffix(settings.fetch("path"))
rooted = ->(paths) { paths.map { |path| File.join(root, path) } }
arguments = [*settings.fetch("options")]
arguments << "--with-opt-include=#{rooted.(settings.fetch("includes")).join(File::PATH_SEPARATOR)}" if settings.fetch("includes").any?
arguments << "--with-opt-lib=#{root}#{settings.fetch("lib")}"
ENV[settings.fetch("variable")] = Shellwords.join(arguments)

if ARGV.include?(arguments.last)
  quoted = rooted.(settings.fetch("quote_includes")).flat_map { |path| ["-iquote", path] }
  configure = lambda do |rbconfig|
    words = lambda do |config, before, after|
      value = rbconfig::MAKEFILE_CONFIG[config]
      escaped = [before, after].map { |list| list.map { |word| Shellwords.escape(word).gsub("$", "$$") } }
      rbconfig::MAKEFILE_CONFIG[config] = [*escaped.first, value, *escaped.last].join(" ")
    end
    words.("CPPFLAGS", [], settings.fetch("defines").map { |define| "-D#{define}" } + quoted)
    words.("LIBS", rooted.(settings.fetch("archives")) + settings.fetch("linkopts"), [])
  end
  ($rules_ruby_rbconfig_hooks ||= []) << configure
  configure.(::RbConfig) unless ENV["RULES_RUBY_TARGET_RBCONFIG"]
end
