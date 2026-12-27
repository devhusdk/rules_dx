defmodule Hello do
  @moduledoc false

  def sign(value) do
    :crypto.hash(:sha256, :hello_words.trim(:jsx.encode(value)))
    |> Hello.Crypto.sign()
  end

  def name, do: Hello.Name.name()
end
