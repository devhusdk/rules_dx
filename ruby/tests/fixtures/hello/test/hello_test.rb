# frozen_string_literal: true

require_relative "../hello"

got = Hello.hello("world")
if got != "hello world"
  warn "FAIL: got '#{got}'"
  exit 1
end
puts "PASS"
