package conformance

import org.scalatest.flatspec.AnyFlatSpec

class IgnoredSpec extends AnyFlatSpec {
  "a registered test" should "not run" ignore {
    fail("an ignored test ran")
  }
}
