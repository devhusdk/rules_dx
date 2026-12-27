import scala.collection.mutable.{ListBuffer as Buffer}

enum Unused:
  case Once, Twice

object Unused:
  def twice(n: Int): Int =
    val spare = n
    n * 2
