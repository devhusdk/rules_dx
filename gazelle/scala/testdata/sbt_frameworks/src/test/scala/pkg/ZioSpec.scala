package pkg

import zio.test._

object ZioSpec extends ZIOSpecDefault {
  def spec = test("adds")(assertTrue(1 + 1 == 2))
}
