package image_demo;

/** Prints a greeting from the image demo. */
public final class Hello {
  /** Logs the greeting. */
  private static final System.Logger LOGGER = System.getLogger("image_demo.Hello");

  private Hello() {}

  /** Prints the greeting. */
  public static void main(final String[] args) {
    LOGGER.log(System.Logger.Level.INFO, "hello from java");
  }
}
