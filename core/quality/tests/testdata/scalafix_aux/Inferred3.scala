package scalafix_aux

import scala.collection.immutable.ListMap

enum Level:
  case Low, High

object Inferred:
  def level(high: Boolean) = if high then Level.High else Level.Low

  def names = ListMap(Level.Low -> "low")
