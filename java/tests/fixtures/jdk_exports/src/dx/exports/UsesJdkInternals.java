package dx.exports;

import com.sun.tools.javac.util.StringUtils;
import java.util.Objects;

/** Calls a class that the JDK exports to no one. */
public final class UsesJdkInternals {
  private UsesJdkInternals() {}

  /**
   * Lowers a name with the compiler's own helper.
   *
   * @param args unused
   */
  public static void main(String[] args) {
    if (!Objects.equals(StringUtils.toLowerCase("DX"), "dx")) {
      throw new AssertionError("the lower case of DX is dx");
    }
  }
}
