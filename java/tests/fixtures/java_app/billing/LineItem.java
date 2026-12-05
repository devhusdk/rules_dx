package billing;

/** One invoiced line. */
public final class LineItem {
  /** The sku. */
  private final String skuCode;

  /** The quantity. */
  private final int unitCount;

  /** The cents. */
  private final int unitCents;

  /** Creates a line. */
  public LineItem(final String skuCode, final int unitCount, final int unitCents) {
    this.skuCode = skuCode;
    this.unitCount = unitCount;
    this.unitCents = unitCents;
  }

  /** Returns the item code. */
  public String sku() {
    return skuCode;
  }

  /** Returns the number of units. */
  public int quantity() {
    return unitCount;
  }

  /** Returns the unit price in cents. */
  public int cents() {
    return unitCents;
  }

  /** Returns quantity times unit price in cents. */
  public long total() {
    return (long) unitCount * unitCents;
  }
}
