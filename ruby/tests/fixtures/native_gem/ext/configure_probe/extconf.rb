# frozen_string_literal: true

require "mkmf"

append_cppflags("-DPROBE_FLAG=1")
abort "mkmf drops the flags of the gem" unless try_compile(<<~C)
  #ifndef PROBE_FLAG
  #error
  #endif
  int main(void) { return 0; }
C

abort "the bundled library does not build" unless system("sh", "configure") && system("make", "-f", "library.mk")
abort "the bundled library does not link" unless find_library("bundled", "bundled_answer", Dir.pwd)

create_makefile("configure_probe/configure_probe")
