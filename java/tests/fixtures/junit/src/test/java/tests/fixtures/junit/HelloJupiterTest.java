// Seed Java Jupiter test; consumer of the qualified JUnit 6.1.3 runner.
package tests.fixtures.junit;

import static org.junit.jupiter.api.Assertions.assertEquals;

import hello.Hello;
import org.junit.jupiter.api.Test;

/** Tests for hello jupiter. */
class HelloJupiterTest {
  /** Test case: test hello. */
  @Test
  void testHello() {
    assertEquals("hello world", Hello.hello("world"));
  }
}
