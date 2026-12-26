package versions

enum Color:
  case Red, Green

object Colors:
  given Ordering[Color] = Ordering.by(_.ordinal)

  extension (color: Color)
    def next: Color = if color == Color.Red then Color.Green else Color.Red
