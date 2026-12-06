defmodule DxRuntimeProbe do
  def versions, do: {System.version(), System.otp_release()}

  def boom, do: raise("boom")

  def source_file, do: __ENV__.file
end
