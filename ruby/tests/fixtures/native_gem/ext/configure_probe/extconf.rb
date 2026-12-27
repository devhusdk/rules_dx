# frozen_string_literal: true

require "mkmf"

append_cppflags("-DPROBE_FLAG=1")
abort "mkmf drops the flags of the gem" unless $CPPFLAGS.include?("-DPROBE_FLAG=1")

abort "the bundled library does not build" unless system("sh", "configure") && system("make", "-f", "library.mk")
$LIBPATH.unshift(Dir.pwd)
abort "the bundled library does not link" unless have_library("bundled", "bundled_answer")

create_makefile("configure_probe/configure_probe")
