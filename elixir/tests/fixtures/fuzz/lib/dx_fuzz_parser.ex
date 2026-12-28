defmodule DxFuzzParser do
  @moduledoc false

  @spec parse(binary()) :: :ok
  def parse(<<a, b, c, d, _rest::binary>>), do: first(a, b, c, d)
  def parse(_data), do: :ok

  defp first(a, b, c, d) do
    if a == ?F, do: second(b, c, d), else: :ok
  end

  defp second(b, c, d) do
    if b == ?U, do: third(c, d), else: :ok
  end

  defp third(c, d) do
    if c == ?Z, do: fourth(d), else: :ok
  end

  defp fourth(d) do
    if d == ?Z, do: raise("planted bug"), else: :ok
  end
end
