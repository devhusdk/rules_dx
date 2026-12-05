package spotbugs_owned;

import org.junit.Assert;
import org.junit.Test;

/** Checks the size. */
public class ImplicitTest {
  /** Size is one. */
  @Test
  public void sizeIsOne() {
    Assert.assertEquals(1, Clean.size());
  }
}
