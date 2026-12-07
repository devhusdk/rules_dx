package billing;

import static com.google.common.base.Preconditions.checkArgument;

import com.google.common.collect.ImmutableList;
import java.util.List;

/** An invoice with its lines. */
public final class Invoice {
  /** The id. */
  private final String invoiceId;

  /** The customer. */
  private final String customerName;

  /** The items. */
  private final ImmutableList<LineItem> lineItems;

  /** Creates an invoice and rejects blank ids and customers. */
  public Invoice(
      final String invoiceId, final String customerName, final List<LineItem> lineItems) {
    checkArgument(!invoiceId.isBlank(), "id is blank");
    checkArgument(!customerName.isBlank(), "customer is blank");
    this.invoiceId = invoiceId;
    this.customerName = customerName;
    this.lineItems = ImmutableList.copyOf(lineItems);
  }

  /** Returns the invoice id. */
  public String id() {
    return invoiceId;
  }

  /** Returns the customer name. */
  public String customer() {
    return customerName;
  }

  /** Returns the lines. */
  public ImmutableList<LineItem> items() {
    return lineItems;
  }

  /** Returns the sum of all lines in cents. */
  public long total() {
    long sum = 0;
    for (final LineItem item : lineItems) {
      sum += item.total();
    }
    return sum;
  }
}
