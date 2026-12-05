package billing;

import static org.junit.Assert.assertEquals;

import com.google.common.collect.ImmutableList;
import java.util.List;
import java.util.SortedMap;
import org.junit.Test;

/** Tests for totals. */
public class TotalsTest {
  private static Invoice invoice(
      final String invoiceId, final String customer, final int quantity, final int cents) {
    return new Invoice(invoiceId, customer, ImmutableList.of(new LineItem("sku", quantity, cents)));
  }

  /** Test case: sums all invoices. */
  @Test
  public void sumsAllInvoices() {
    final List<Invoice> invoices =
        ImmutableList.of(invoice("1", "b", 2, 50), invoice("2", "a", 1, 25));
    assertEquals(125, Totals.all(invoices));
  }

  /** Test case: groups by customer in order. */
  @Test
  public void groupsByCustomerInOrder() {
    final List<Invoice> invoices =
        ImmutableList.of(
            invoice("1", "b", 2, 50), invoice("2", "a", 1, 25), invoice("3", "b", 1, 1));
    final SortedMap<String, Long> sums = Totals.byCustomer(invoices);
    assertEquals(ImmutableList.of("a", "b"), ImmutableList.copyOf(sums.keySet()));
    assertEquals(Long.valueOf(101), sums.get("b"));
  }

  /** Test case: large lines do not overflow. */
  @Test
  public void largeLinesDoNotOverflow() {
    assertEquals(1_000_000_000_000L, invoice("1", "a", 1_000_000, 1_000_000).total());
  }

  /** Test case: formats money. */
  @Test
  public void formatsMoney() {
    assertEquals("0.05", Totals.money(5));
    assertEquals("51.00", Totals.money(5100));
  }
}
