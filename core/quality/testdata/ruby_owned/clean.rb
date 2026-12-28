#!/usr/bin/env ruby
# frozen_string_literal: true
# typed: true

module Clean
  def self.add(left, right)
    left + right
  end

  def self.pair(left, right)
    { left:, right: }
  end
end
