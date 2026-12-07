package dx.fixture.shapes

/** A shape that scales by one factor. */
trait Scalable {

  /** Returns this shape scaled by `factor`. */
  def scale(factor: Double): Shape
}

/** A shape that scales by two factors. */
trait Stretchable {

  /** Returns this shape scaled by `horizontal` and `vertical`. */
  def scale(horizontal: Double, vertical: Double): Shape
}
