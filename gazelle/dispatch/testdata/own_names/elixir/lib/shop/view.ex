defmodule Shop.View do
  @moduledoc "The total that a view shows."

  def total, do: Shop.Model.price() + 1
end
