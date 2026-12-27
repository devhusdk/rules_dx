defmodule DxRuntimeProbe do
  @moduledoc false

  def versions, do: {System.version(), System.otp_release()}

  def source_file, do: __ENV__.file

  def source_dir, do: __DIR__
end

defmodule DxRuntimeProbe.Versioned do
  @moduledoc false

  @vsn "2.1"

  def ok, do: :ok
end

defmodule DxRuntimeProbe.Paths do
  @moduledoc false

  def data(name), do: "#{__DIR__}/data/#{name}"
end

defmodule DxRuntimeProbe.Priv do
  @moduledoc false

  @greeting Application.app_dir(:dx_runtime_probe, "priv/greeting.txt")
  @external_resource @greeting
  @text File.read!(@greeting)

  def compiled, do: @text

  def loaded,
    do:
      :dx_runtime_probe
      |> Application.app_dir("priv/greeting.txt")
      |> File.read!()
end
