package conformance

import utest._
import utest.framework.TestCallTree
import utest.framework.Tree

object UtestTests extends TestSuite {
  private type Inner = IndexedSeq[TestCallTree]

  private val body = new TestCallTree(
    Left[Any, Inner](Predef.assert(Greet.greet("world").equals("hello world")))
  )

  val tests: Tests =
    Tests(
      Tree("", Tree("greets")),
      new TestCallTree(Right[Any, Inner](IndexedSeq(body)))
    )
}
