package quality.testdata.jvm_owned

import scala.collection.mutable.ListBuffer

object ScalaUnusedSilenced {
  def value: Int = 3

  def reportedWart: Any = List(1).asInstanceOf[Any]
}
