package spotbugs_owned;

import org.junit.Assert;
import org.junit.Test;

/** Checks the size. */
public class CleanTest {
  /** Size is one. */
  @Test
  public void sizeIsOne() {
    Assert.assertEquals(1, Clean.size());
  }
}
