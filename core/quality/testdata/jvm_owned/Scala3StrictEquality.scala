package quality.testdata.jvm_owned

final class Token(val id: Int)

object Scala3StrictEquality:
  def same(left: Token, right: Token): Boolean = left == right
