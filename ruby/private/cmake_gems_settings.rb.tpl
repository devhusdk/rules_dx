# frozen_string_literal: true

require "fileutils"
require "rbconfig"

settings = {settings}
root = __FILE__.delete_suffix(settings.fetch("path"))
bin = File.join(root, File.dirname(settings.fetch("cmake")))

unless ENV["PATH"].to_s.start_with?(bin + File::PATH_SEPARATOR)
  ENV["PATH"] = [bin, ENV["PATH"]].join(File::PATH_SEPARATOR)
  # Why: FindRuby of CMake otherwise takes a Ruby of the machine.
  ENV["Ruby_ROOT"] = RbConfig::CONFIG["prefix"]

  if RbConfig::CONFIG["host_os"].include?("mingw")
    # Why: a MinGW makefile names cmd.exe as its shell, which the MSYS make of RubyInstaller starts with -c, and cmd.exe then waits for input.
    ENV["CMAKE_GENERATOR"] = "MSYS Makefiles"
  elsif ENV["CC"]
    # Why: CMake splits CC into a compiler and one argument, which loses the quotes of the toolchain flags.
    compilers = File.join(root, "dx_cmake")
    FileUtils.mkdir_p(compilers)
    %w[CC CXX].each do |variable|
      wrapper = File.join(compilers, variable.downcase)
      File.write(wrapper, "#!/bin/sh\neval exec \"$DX_CMAKE_#{variable}\" '\"$@\"'\n")
      File.chmod(0o755, wrapper)
      ENV["DX_CMAKE_#{variable}"] = ENV.fetch(variable)
      ENV[variable] = wrapper
    end
  end
end
