require "mkmf"

abort "a program that uses libm does not link" unless have_library("m", "cos", "math.h")
abort "a compiled program does not run" unless try_run("int main(void) { return 0; }")

create_makefile("native_probe/native_probe")
