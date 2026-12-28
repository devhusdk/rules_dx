package app

import cats.implicits._
import io.circe.Decoder
import io.circe.generic.semiauto._

final case class Joke(text: String)

object Joke {
  implicit val decoder: Decoder[Joke] = deriveDecoder
  val texts: List[String] = List(Option("one"), None).flattenOption
}
