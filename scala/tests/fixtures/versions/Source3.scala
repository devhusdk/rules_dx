package versions

import scala.collection.immutable.{Vector as Row}

object Numbers {
  val Most: Int = 1_000_000

  def all(numbers: Int*): Row[Int] = Row(numbers*)
}
