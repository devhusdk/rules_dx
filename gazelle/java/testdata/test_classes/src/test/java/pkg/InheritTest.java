package demo;

import org.junit.jupiter.api.Test;

abstract class Shared {
  @Test
  void shared() {}
}

class InheritTest extends Shared {}

class SecondInheritTest extends Shared {}
