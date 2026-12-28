package matrix;

import java.lang.annotation.Retention;
import java.lang.annotation.RetentionPolicy;

public final class SpotbugsIgnored {
  private SpotbugsIgnored() {}

  @Retention(RetentionPolicy.CLASS)
  @interface SuppressFBWarnings {
    String[] value();

    String justification() default "";
  }

  @SuppressFBWarnings(
      value = {"NP_ALWAYS_NULL", "NP_LOAD_OF_KNOWN_NULL_VALUE"},
      justification = "the plugin needs it")
  public static int hushed() {
    String value = null;
    return value.length();
  }

  public static int reported() {
    String value = null;
    return value.length();
  }
}
