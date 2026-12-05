package com.example.app;

import com.example.api.User;

/** Consumes the generated user type. */
public final class App {
  /** The user. */
  private final User user;

  /** Creates the app. */
  public App(final User user) {
    this.user = user;
  }

  /** Returns the user. */
  public User user() {
    return user;
  }
}
