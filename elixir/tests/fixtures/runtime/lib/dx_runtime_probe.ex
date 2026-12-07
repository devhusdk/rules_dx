defmodule DxRuntimeProbe do
  def versions, do: {System.version(), System.otp_release()}

  def source_file, do: __ENV__.file

  def source_dir, do: __DIR__
end

defmodule DxRuntimeProbe.Versioned do
  @vsn "2.1"

  def ok, do: :ok
end

defmodule DxRuntimeProbe.Paths do
  def data(name), do: "#{__DIR__}/data/#{name}"
end
