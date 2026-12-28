defmodule DxElixirIgnored do
  # the plugin needs it
  @dialyzer {:nowarn_function, hushed: 0}

  @spec hushed() :: atom()
  def hushed, do: 42
end
