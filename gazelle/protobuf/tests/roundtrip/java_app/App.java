package java_app;

import com.example.api.User;

/** Consumes the generated user type. */
public final class App {
  /** The user's name. */
  private final String name;

  /** Creates the app. */
  public App(final User user) {
    this.name = user.getName();
  }

  /** Returns the user's name. */
  public String name() {
    return name;
  }
}
