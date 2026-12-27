defmodule Settings do
  @moduledoc false

  @flavor Application.compile_env!(:settings, :flavor)

  def compiled, do: @flavor

  def running, do: Application.fetch_env!(:settings, :flavor)
end
