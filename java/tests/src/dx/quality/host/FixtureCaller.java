package dx.quality.host;

import java.io.IOException;

/** Stands in for quality_exec: calls one tool and waits for the answer. */
public final class FixtureCaller {
  private FixtureCaller() {}

  /** Calls the tool whose binary is the first argument. */
  public static void main(final String... args) throws IOException {
    System.err.println("called " + args[0]);
    System.out.println("{\"argv\":[\"" + args[0] + "\"],\"cwd\":\"\"}");
    System.in.read();
  }
}
