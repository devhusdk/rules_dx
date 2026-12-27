defmodule Pinned do
  @moduledoc false

  @flavor Application.compile_env!(:pinned, :flavor)

  def compiled, do: @flavor

  def running, do: Application.fetch_env!(:pinned, :flavor)
end
