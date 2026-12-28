package pkg

import verify.BasicTestSuite

object VerifySuite extends BasicTestSuite {
  test("adds") {
    assert(1 + 1 == 2)
  }
}
