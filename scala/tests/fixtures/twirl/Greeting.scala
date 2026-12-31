package models

object Greeting {
  @deprecated("Use the name.", "1.0") def old(name: String): String = name
}
