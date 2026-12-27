# frozen_string_literal: true

require_relative "greeting"

module GenbinaryTool
  def self.line
    GenbinaryGreeting::TEXT
  end
end

puts GenbinaryTool.line if __FILE__ == $PROGRAM_NAME
