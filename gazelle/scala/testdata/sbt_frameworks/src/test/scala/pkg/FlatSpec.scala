package pkg

import org.scalatest.flatspec.AnyFlatSpec

class FlatSpec extends AnyFlatSpec {
  "one" should "add" in assert(1 + 1 == 2)
}
