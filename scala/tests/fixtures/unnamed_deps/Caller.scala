package fixtures.unnamed

object Caller {
  def inferred: String = Facade.token.text

  def implicitArgument: String = Facade.name(1)

  def expanded: String = Facade.generated
}
