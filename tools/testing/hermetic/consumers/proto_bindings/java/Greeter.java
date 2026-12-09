package com.example.app;

import com.example.api.v1.Greeting;

/** Round-trips a greeting through its proto bytes. */
public final class Greeter {
  private Greeter() {}

  /** Builds a greeting and parses it back from its bytes. */
  public static Greeting roundTrip(final String name, final int times) throws Exception {
    final Greeting greeting = Greeting.newBuilder().setName(name).setTimes(times).build();
    return Greeting.parseFrom(greeting.toByteArray());
  }
}
