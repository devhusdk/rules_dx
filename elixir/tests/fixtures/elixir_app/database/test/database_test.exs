defmodule DatabaseTest do
  use ExUnit.Case, async: true

  alias Exqlite.Sqlite3

  test "the C code of a Hex package runs" do
    {:ok, connection} = Sqlite3.open(":memory:")

    :ok =
      Sqlite3.execute(connection, "create virtual table notes using fts5(body)")

    :ok =
      Sqlite3.execute(
        connection,
        "insert into notes values ('red pears'), ('figs')"
      )

    {:ok, statement} =
      Sqlite3.prepare(
        connection,
        "select body from notes where notes match 'pears'"
      )

    assert Sqlite3.fetch_all(connection, statement) == {:ok, [["red pears"]]}
  end
end
