# frozen_string_literal: true

require File.join(ENV.fetch("RUNFILES_DIR"), "%{driver}")
DxRubyFuzz.run("%{harness}", "%{ruzzy}", "%{cruzzy}")
