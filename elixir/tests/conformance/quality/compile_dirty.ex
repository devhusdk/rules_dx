defmodule CompileDirty do
  @moduledoc false

  @spec answer() :: 42
  def answer do
    unused = 41
    42
  end
end
