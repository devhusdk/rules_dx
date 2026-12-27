defmodule DxRuntimeProbe.Words do
  @moduledoc false

  @compiled :dx_runtime_words.all()

  def compiled, do: @compiled
  def loaded, do: :dx_runtime_words.all()
end
