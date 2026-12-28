package fixtures.profiles

object Ignored {
  def line: String = null // scalafix:ok DisableSyntax.null; the plugin needs it

  // scalafix:off DisableSyntax.null; the plugin needs it
  def range: String = null
  // scalafix:on DisableSyntax.null

  def reported: String = null
}
