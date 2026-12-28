package conformance;

/** The OtherTest fixture, which fails on purpose. */
public final class OtherTest extends BaseTest {
  @Override
  protected String expected() {
    return "goodbye world";
  }
}
