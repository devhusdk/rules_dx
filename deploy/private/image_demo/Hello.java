package image_demo;

public final class Hello {
  private static final System.Logger LOGGER = System.getLogger("image_demo.Hello");

  private Hello() {}

  public static void main(final String[] args) {
    LOGGER.log(System.Logger.Level.INFO, "hello from java");
  }
}
