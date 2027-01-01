package warnings

object PartialMatch {
  def size(a: Option[Int]): Int = a match {
    case Some(n) => n
  }
}
