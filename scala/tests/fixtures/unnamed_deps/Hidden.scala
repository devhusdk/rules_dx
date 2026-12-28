package fixtures.unnamed.hidden

final class Token(val text: String)

trait Shape[A] {
  def name(value: A): String
}

object Shape {
  implicit val intShape: Shape[Int] = new Shape[Int] {
    override def name(value: Int): String = value.toString
  }
}

object Generated {
  def text: String = "generated"
}
