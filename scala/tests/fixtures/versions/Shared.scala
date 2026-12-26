package versions

object Shared {
  def sign(number: Int): Int = if (number < 0) -1 else 1
}
