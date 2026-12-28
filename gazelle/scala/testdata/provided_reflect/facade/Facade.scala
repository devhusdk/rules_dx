package facade

import scala.language.experimental.macros
import scala.reflect.macros.blackbox

object Facade {
  def generated: String = macro generatedImpl

  def generatedImpl(c: blackbox.Context): c.Tree = {
    import c.universe._
    q""" "text" """
  }

  val mirror = scala.reflect.runtime.universe
}
