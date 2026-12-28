package fixtures.unnamed

import fixtures.unnamed.hidden.Shape
import fixtures.unnamed.hidden.Token

import scala.reflect._

object Facade {
  def token: Token = new Token("token")

  def name[A](value: A)(implicit shape: Shape[A]): String = shape.name(value)

  def generated: String = macro generatedImpl

  def generatedImpl(c: macros.blackbox.Context): c.Tree = {
    import c.universe._
    q"_root_.fixtures.unnamed.hidden.Generated.text"
  }
}
