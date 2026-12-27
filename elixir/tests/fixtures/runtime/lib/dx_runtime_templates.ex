defmodule DxRuntimeProbe.Templates do
  @moduledoc false

  @from_project File.read!("lib/templates/greeting.txt")
  @from_source File.read!(Path.join(__DIR__, "templates/greeting.txt"))

  def from_project, do: @from_project
  def from_source, do: @from_source

  def check(true), do: :ok
  def check(false), do: raise("failed")
end
