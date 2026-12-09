package com.example.app;

import com.example.api.v1.Greeting;

public final class Greeter {
  private Greeter() {}

  public static Greeting roundTrip(final String name, final int times) throws Exception {
    final Greeting greeting = Greeting.newBuilder().setName(name).setTimes(times).build();
    return Greeting.parseFrom(greeting.toByteArray());
  }
}
