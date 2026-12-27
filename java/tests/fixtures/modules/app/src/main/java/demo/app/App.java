package demo.app;

import demo.text.Shout;
import java.util.Objects;

/** Uses the text module. */
public final class App {
  private App() {}

  /** Fails when the text module returns another text. */
  public static void main(final String[] args) {
    if (!Objects.equals(Shout.of("hello"), "hello!")) {
      throw new IllegalStateException("the text module returned another text");
    }
  }
}
