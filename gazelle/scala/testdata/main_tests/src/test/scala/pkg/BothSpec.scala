package demo

import org.scalatest.flatspec.AnyFlatSpec

class BothSpec extends AnyFlatSpec {
  "it" should "add" in assert(1 + 1 == 2)
}

object BothSpec extends App {
  new BothSpec().execute()
}
