# frozen_string_literal: true

require "mkmf"

if RbConfig::CONFIG["host_os"].include?("linux")
  system_directories = ENV.fetch("PATH").split(":") & %w[/bin /usr/bin /usr/local/bin]
  abort "the gem sees the programs in #{system_directories.join(" and ")}" unless system_directories.empty?
end
abort "a program that uses libm does not link" unless have_library("m", "cos", "math.h")
runs = CONFIG["host"] == RbConfig::CONFIG["host"]
abort "a compiled program does not run" if runs && !try_run("int main(void) { return 0; }")

abort "the option of the build is not set" unless enable_config("greeting")
abort "the library of the build is not found" unless have_header("greeting.h") && have_library("greeting", "greeting")

create_makefile("native_probe/native_probe")
