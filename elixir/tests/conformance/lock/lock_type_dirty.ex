defmodule LockTypeDirty do
  @moduledoc false

  @spec decode() :: :decoded
  def decode, do: Jason.decode("1", [])
end
