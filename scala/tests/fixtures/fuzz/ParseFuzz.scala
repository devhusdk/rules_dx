package tests.fixtures.fuzz

object ParseFuzz {
  def fuzzerTestOneInput(data: Array[Byte]): Unit = {
    require(
      !data.startsWith("fuz".getBytes("UTF-8")),
      "planted crash"
    )
  }
}
