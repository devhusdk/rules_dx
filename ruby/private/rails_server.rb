# frozen_string_literal: true

require "rails/all"

Dir.chdir(File.join(ENV.fetch("BUILD_WORKSPACE_DIRECTORY"), ENV.fetch("DX_RAILS_ROOT")))
ARGV.unshift("server") if ARGV.empty? || ARGV.first.start_with?("-")
load File.expand_path("bin/rails")
