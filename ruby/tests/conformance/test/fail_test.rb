# frozen_string_literal: true

require File.expand_path("../greet", File.dirname($0))

if greet("world") != "goodbye world"
  warn "failing_case"
  exit 1
end
