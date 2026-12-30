# frozen_string_literal: true

require "rack"

# Greets people.
module Greet
  def self.greet(name)
    "hello #{Rack::Utils.escape_html(name)}"
  end
end
