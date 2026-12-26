# typed: true
# frozen_string_literal: true

module TypeDirty
  def self.broken
    UndeclaredName.call
  end
end
