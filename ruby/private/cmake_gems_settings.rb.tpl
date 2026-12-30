# frozen_string_literal: true

require "fileutils"
require "rbconfig"
require "shellwords"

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
  end
end

directory = File.join(root, "dx_cmake")

wrap_compilers = lambda do
  next if RbConfig::CONFIG["host_os"].include?("mingw")

  # Why: CMake splits CC into a compiler and one argument, which loses the quotes of the toolchain flags.
  %w[CC CXX].each do |variable|
    wrapper = File.join(directory, variable.downcase)
    next unless ENV[variable] && ENV[variable] != wrapper

    FileUtils.mkdir_p(directory)
    File.write(wrapper, "#!/bin/sh\neval exec \"$DX_CMAKE_#{variable}\" '\"$@\"'\n")
    File.chmod(0o755, wrapper)
    ENV["DX_CMAKE_#{variable}"] = ENV.fetch(variable)
    ENV[variable] = wrapper
  end
end

if ENV["RULES_RUBY_TARGET_RBCONFIG"]
  interpreter = RbConfig.ruby
  # Why: a cross install has the compilers and the RbConfig of the target only once that RbConfig loads.
  (RULES_RUBY_RBCONFIG_HOOKS ||= []) << lambda do |rbconfig|
    wrap_compilers.call
    FileUtils.mkdir_p(directory)
    ruby = File.join(directory, "ruby")
    toolchain = File.join(directory, "toolchain.cmake")
    unless File.exist?(toolchain)
      File.write(ruby, "#!/bin/sh\nDX_CROSS_RUBY=1 exec #{interpreter.shellescape} \"$@\"\n")
      File.chmod(0o755, ruby)
      File.write(toolchain, <<~CMAKE)
        set(CMAKE_SYSTEM_NAME Linux)
        set(CMAKE_SYSTEM_PROCESSOR #{rbconfig::CONFIG["host_cpu"]})
        set(Ruby_EXECUTABLE "#{ruby}" CACHE FILEPATH "")
      CMAKE
    end
    ENV["CMAKE_TOOLCHAIN_FILE"] = toolchain
    ENV["Ruby_ROOT"] = rbconfig::CONFIG["prefix"]
  end
else
  wrap_compilers.call
end
