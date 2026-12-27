defmodule PinnedTest do
  use ExUnit.Case

  test "keeps the environment its app names" do
    assert {Pinned.compiled(), Pinned.running()} == {"prod", "prod"}
  end
end
