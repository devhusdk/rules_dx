package dx.fixture.shapes;

/** A closed figure that can report its area. */
@FunctionalInterface
public interface Shape {
  /**
   * Returns the area of this shape.
   *
   * @return the area in square units
   */
  double area();
}
