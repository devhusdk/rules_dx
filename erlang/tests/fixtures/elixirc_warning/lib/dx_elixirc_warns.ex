defmodule DxElixircWarns do
  @moduledoc false

  IO.warn("compiled in " <> __DIR__)

  def run(value) do
    unused = value + 1
    :ok
  end

  defp helper do
    :ok
  end
end
