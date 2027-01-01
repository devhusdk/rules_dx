defmodule UndefinedCall do
  @moduledoc false
  def call, do: Missing.Module.run()
end
