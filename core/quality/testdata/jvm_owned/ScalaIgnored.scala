package quality.testdata.jvm_owned

import scala.annotation.nowarn

object ScalaIgnored {
  // the plugin needs it
  @nowarn("cat=unused")
  private def hushedAbove: Int = 1

  @nowarn("cat=unused") // the plugin needs it
  private def hushedBeside: Int = 1

  // the plugin needs it
  @SuppressWarnings(Array("org.wartremover.warts.Null"))
  def hushedWart: String = null

  private def reportedValue: Int = 1

  def reportedWart: Any = List(1).asInstanceOf[Any]
}
