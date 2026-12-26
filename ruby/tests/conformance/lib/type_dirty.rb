# typed: true
# frozen_string_literal: true

# Calls a constant that does not exist.
module TypeDirty
  def self.broken
    UndeclaredName.call
  end
end
