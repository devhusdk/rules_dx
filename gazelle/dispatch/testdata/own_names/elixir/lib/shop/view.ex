defmodule Shop.View do
  def total, do: Shop.Model.price() + 1
end
