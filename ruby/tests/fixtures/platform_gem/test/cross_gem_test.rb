# frozen_string_literal: true

AARCH64 = 183

extensions = Dir.glob(File.expand_path("ruby/*/gems/sqlite3-*/lib/**/*.so", ENV.fetch("GEMS")))
machines = extensions.map { |file| File.binread(file, 2, 18).unpack1("v") }.uniq

abort "expected aarch64 extensions, got #{machines}: #{extensions.join("\n")}" unless machines == [AARCH64]
