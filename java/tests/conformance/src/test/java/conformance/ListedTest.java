package conformance;

/** The ListedTest fixture, which passes. */
public final class ListedTest extends BaseTest {
  @Override
  protected String expected() {
    return "hello world";
  }
}
