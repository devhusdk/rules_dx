package warnings

object DeprecatedCall {
  @deprecated("old", "1") def old: Int = 1
  def use: Int = old
}
