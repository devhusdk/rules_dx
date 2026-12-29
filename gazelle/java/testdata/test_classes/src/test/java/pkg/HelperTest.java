package demo;

import org.junit.jupiter.api.Test;

abstract class Base {
  @Test
  void shared() {}
}

class HelperTest extends Base {}

class Fixture {
  int size() {
    return 1;
  }
}

interface Clock {}
