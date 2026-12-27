package versions

enum Color:
  case Red, Green

object Colors:
  given Ordering[Color] = Ordering.by(_.ordinal)

  extension (color: Color)
    def next: Color = color match
      case Color.Red   => Color.Green
      case Color.Green => Color.Red
