defmodule DecimalUser do
  @moduledoc "A fetched dependency that no rule may own."

  def f, do: Decimal.new(1)
end
