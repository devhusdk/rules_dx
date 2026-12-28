# frozen_string_literal: true

require_relative "parser"

Ruzzy.fuzz(
  lambda do |data|
    Parser.parse(data)
    0
  end
)
