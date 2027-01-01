defmodule UnusedVariable do
  @moduledoc false
  def add(a, b) do
    unused = a
    b
  end
end
