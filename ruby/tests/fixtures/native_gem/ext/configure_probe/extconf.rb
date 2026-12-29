# frozen_string_literal: true

require "mkmf"

append_cppflags("-DPROBE_FLAG=1")
abort "mkmf drops the flags of the gem" unless try_compile(<<~C)
  #ifndef PROBE_FLAG
  #error
  #endif
  int main(void) { return 0; }
C

host = CONFIG["host"]
configure = ["sh", "configure", *("--host=#{host}" if host != RbConfig::CONFIG["host"])]
abort "the bundled library does not build" unless system(*configure) && system("make", "-f", "library.mk")
if RbConfig::CONFIG["host_os"].include?("linux")
  ENV["PKG_CONFIG_PATH"] = Dir.pwd
  packages = IO.popen(%w[pkg-config --list-package-names], &:read).split - %w[pkg-config pkgconf]
  abort "pkg-config finds #{packages}" unless packages == ["bundled"]
  abort "the bundled library does not link" unless pkg_config("bundled") && have_func("bundled_answer")
else
  abort "the bundled library does not link" unless find_library("bundled", "bundled_answer", Dir.pwd)
end

create_makefile("configure_probe/configure_probe")
