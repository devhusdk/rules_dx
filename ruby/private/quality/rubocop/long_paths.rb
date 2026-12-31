# frozen_string_literal: true

# Why: the gems in the runfiles of this server go past MAX_PATH, and Ruby opts out of that limit itself only from 4.1.
# Upstream: https://bugs.ruby-lang.org/issues/18947

module DxLongPaths
  PEB_BIT_FIELD = 3
  LONG_PATH_AWARE = 0x80

  def self.enable
    require "fiddle"
    peb = Fiddle::Function.new(Fiddle.dlopen("ntdll.dll")["RtlGetCurrentPeb"], [], Fiddle::TYPE_VOIDP).call
    field = Fiddle::Pointer.new(peb.to_i + PEB_BIT_FIELD, 1)
    field[0] |= LONG_PATH_AWARE
  end
end

DxLongPaths.enable if Gem.win_platform?
