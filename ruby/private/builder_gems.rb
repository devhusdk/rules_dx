# frozen_string_literal: true

require "rbconfig"

target = ENV["RULES_RUBY_TARGET_RBCONFIG"]
program = File.basename($PROGRAM_NAME)
extconf = program == "extconf.rb"
cargo = extconf && File.file?(File.join(File.dirname($PROGRAM_NAME), "Cargo.toml"))
rake = program == "rake" || program.include?("mkrf_conf")

# Why: RubyGems ignores --target-rbconfig for Rake, CMake and Cargo, which read the RbConfig of the Ruby that runs.
if target && (cargo || rake || ENV["DX_CROSS_RUBY"])
  # Why: a Rake task starts Ruby again, to run an extconf.rb or to read RbConfig.
  ENV["DX_CROSS_RUBY"] = "1" if rake
  loaded = Module.new
  Kernel.load(target, loaded)
  source = extconf ? { "srcdir" => File.dirname($PROGRAM_NAME) } : {}
  RbConfig::CONFIG.replace(loaded::RbConfig::CONFIG.merge(source, "CROSS_COMPILING" => "yes"))
  RbConfig::MAKEFILE_CONFIG.replace(loaded::RbConfig::MAKEFILE_CONFIG.merge(source))
  RULES_RUBY_RBCONFIG_HOOKS.each { |hook| hook.call(RbConfig) } if defined?(RULES_RUBY_RBCONFIG_HOOKS)
end
