defprotocol Values.Size do
  @fallback_to_any true
  def size(value)
end

defimpl Values.Size, for: Any do
  def size(_value), do: 0
end

defimpl Values.Size, for: [BitString, PID, Reference] do
  def size(_value), do: 1
end

defmodule Values do
  @moduledoc false
  @adapter Not.Installed.Adapter

  def children, do: [{Handlers, []}, @adapter]
end
