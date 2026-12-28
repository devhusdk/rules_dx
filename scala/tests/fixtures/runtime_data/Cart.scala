package runtimedata

import java.nio.file.Files
import java.nio.file.Paths

object Cart {
  def read(): String =
    Files
      .readString(Paths.get("scala/tests/fixtures/runtime_data/cart.txt"))
      .trim
}
