defmodule DxElixircIgnored do
  # the plugin needs it
  @compile {:no_warn_undefined, DxElixircHushed}

  def ignored, do: DxElixircHushed.run()
end

defmodule DxElixircReported do
  def reported, do: DxElixircMissing.run()
end
