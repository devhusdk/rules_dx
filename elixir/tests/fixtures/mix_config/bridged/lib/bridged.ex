defmodule Bridged do
  @moduledoc false

  @seen :settings_bridge.compiled()

  def seen, do: @seen
end
