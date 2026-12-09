package java_app;

import com.example.api.User;

/** Consumes the generated user type. */
public final class App {
  /** The user's name. */
  private final String owner;

  /** Creates the app. */
  public App(final User user) {
    this.owner = user.getName();
  }

  /** Returns the user's name. */
  public String name() {
    return owner;
  }
}
