package versions

object Countdown {
  def from(start: Int): Int = {
    var left = start
    do {
      left -= 1
    } while (left > 0)
    left
  }
}
