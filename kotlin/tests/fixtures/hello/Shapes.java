package hello;

/** Measures shapes. */
final class Shapes {
  private Shapes() {}

  static int size(Object shape) {
    return switch (shape) {
      case Integer side -> side * side;
      case String name -> name.length();
      default -> 0;
    };
  }
}
