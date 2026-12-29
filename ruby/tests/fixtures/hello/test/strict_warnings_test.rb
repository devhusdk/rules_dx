# frozen_string_literal: true

require "rbconfig"

def raised
  yield
  nil
rescue RuntimeError => e
  e.message
end

# LCOV_EXCL_START - reason: failure path of the test, issue: 14673
def expect(what, passed)
  return if passed

  warn "FAIL: #{what}"
  exit 1
end
# LCOV_EXCL_STOP - reason: end failure path, issue: 14673

%i[deprecated experimental performance].each do |category|
  message = raised { warn "#{category} feature", uplevel: 0, category: category }
  expect("a #{category} warning from project code raises", message.to_s.end_with?("warning: #{category} feature"))
end

library = $LOADED_FEATURES.find { |feature| feature.end_with?("/rbconfig.rb") }
message = raised { Warning.warn("#{library}:1: warning: old\n", category: :deprecated) }
expect("a warning from a library does not raise", message.nil?)
expect("a plain message does not raise", raised { warn "note" }.nil?)

preload = ENV.fetch("RUBYOPT")[/-r\S*rules_dx_strict_warnings\.rb/]
elsewhere = ENV.fetch("TEST_TMPDIR")
{
  "with the same environment" => {},
  "with its own RUBYLIB" => { "RUBYLIB" => elsewhere, "RUBYOPT" => preload },
}.each do |what, env|
  strict = system(env, RbConfig.ruby, "-e", "exit defined?(RulesDxStrictWarnings) ? 0 : 1", chdir: elsewhere)
  expect("a child Ruby in another directory #{what} is strict", strict)
end
