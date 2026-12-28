# frozen_string_literal: true

module DxRubyFuzz
  def self.run(harness, ruzzy, cruzzy)
    runfile = ->(path) { File.join(ENV.fetch("RUNFILES_DIR"), path) }
    if ARGV.reject! { |argument| argument.start_with?("-fork=") }
      warn "ruby_fuzz_test runs one process; --jobs is ignored"
    end
    $LOAD_PATH.unshift(File.dirname(runfile.call(ruzzy)), File.dirname(runfile.call(cruzzy), 2))
    require "ruzzy"
    Ruzzy.trace(runfile.call(harness))
  end
end
