defmodule App.Page do
  @moduledoc File.read!("NOTES.txt")
  require EEx

  EEx.function_from_file(:def, :render, "lib/app/templates/page.html.eex", [
    :assigns
  ])
end
