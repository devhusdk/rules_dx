defmodule Consumer do
  @moduledoc false

  @seen Settings.compiled()

  def seen, do: @seen
end
