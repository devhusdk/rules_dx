package billing;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertThrows;

import com.google.common.collect.ImmutableList;
import java.io.IOException;
import java.io.StringReader;
import org.junit.Test;
import org.junit.experimental.runners.Enclosed;
import org.junit.runner.RunWith;

/** Tests for invoice reader. */
@RunWith(Enclosed.class)
public final class InvoiceReaderTest {
  /** The one. */
  private static final String ONE =
      "[{\"id\":\"A\",\"customer\":\"c\",\"items\":[{\"sku\":\"s\",\"quantity\":2,\"cents\":5}]}]";

  private InvoiceReaderTest() {}

  /** Returns the message of the failure reading {@code json}. */
  static String message(final String json) {
    final InvoiceException failure =
        assertThrows(InvoiceException.class, () -> InvoiceReader.read(new StringReader(json)));
    return failure.getMessage();
  }

  /** Tests for reading valid input. */
  public static final class LoadingTest {
    /** Test case: bundled resource is loaded from the library. */
    @Test
    public void bundledResourceIsLoadedFromTheLibrary() throws InvoiceException, IOException {
      final ImmutableList<Invoice> invoices = InvoiceReader.bundled();
      assertEquals(3, invoices.size());
      assertEquals("INV-1001", invoices.get(0).id());
      assertEquals("washer-m6", invoices.get(0).items().get(1).sku());
      assertEquals(200, invoices.get(0).items().get(1).quantity());
    }

    /** Test case: reads one invoice. */
    @Test
    public void readsOneInvoice() throws InvoiceException {
      final ImmutableList<Invoice> invoices = InvoiceReader.read(new StringReader(ONE));
      assertEquals(1, invoices.size());
      assertEquals(10, invoices.get(0).total());
    }

    /** Test case: generated build info carries the schema file. */
    @Test
    public void generatedBuildInfoCarriesTheSchemaFile() {
      assertEquals(3, BuildInfo.SCHEMA);
    }

    /** Test case: missing resource is reported. */
    @Test
    public void missingResourceIsReported() {
      final IOException failure =
          assertThrows(IOException.class, () -> InvoiceReader.fromResource("/billing/absent.json"));
      assertEquals("missing resource /billing/absent.json", failure.getMessage());
    }
  }

  /** Tests for rejected numbers. */
  public static final class NumberTest {
    /** Test case: rejects negative quantity. */
    @Test
    public void rejectsNegativeQuantity() {
      assertEquals(
          "quantity must be a whole number from 0 to 1000000",
          message(ONE.replace("\"quantity\":2", "\"quantity\":-1")));
    }

    /** Test case: rejects quantity above the limit. */
    @Test
    public void rejectsQuantityAboveTheLimit() {
      assertEquals(
          "quantity must be a whole number from 0 to 1000000",
          message(ONE.replace("\"quantity\":2", "\"quantity\":1000001")));
    }

    /** Test case: rejects fractional price. */
    @Test
    public void rejectsFractionalPrice() {
      assertEquals(
          "cents must be a whole number from 0 to 1000000",
          message(ONE.replace("\"cents\":5", "\"cents\":5.5")));
    }

    /** Test case: rejects wrong type. */
    @Test
    public void rejectsWrongType() {
      assertEquals(
          "quantity must be a number",
          message(ONE.replace("\"quantity\":2", "\"quantity\":\"2\"")));
    }
  }

  /** Tests for rejected document shapes. */
  public static final class ShapeTest {
    /** Test case: rejects blank customer. */
    @Test
    public void rejectsBlankCustomer() {
      assertEquals(
          "customer is blank", message(ONE.replace("\"customer\":\"c\"", "\"customer\":\" \"")));
    }

    /** Test case: rejects non array. */
    @Test
    public void rejectsNonArray() {
      assertEquals("invoice file must hold an array", message("{}"));
    }

    /** Test case: rejects items that are not an array. */
    @Test
    public void rejectsItemsThatAreNotAnArray() {
      assertEquals(
          "items must be an array", message("[{\"id\":\"A\",\"customer\":\"c\",\"items\":{}}]"));
    }

    /** Test case: rejects non string field. */
    @Test
    public void rejectsNonStringField() {
      assertEquals(
          "customer must be a string",
          message(ONE.replace("\"customer\":\"c\"", "\"customer\":3")));
    }

    /** Test case: rejects json that only alenient parser accepts. */
    @Test
    public void rejectsJsonThatOnlyALenientParserAccepts() {
      final String[] lenient = {
        "[{'id':'A','customer':'c','items':[]}]",
        "[{id:\"A\",customer:\"c\",items:[]}]",
        "// note\n" + ONE,
        ONE + " []",
        "[{\"id\":\"A\",\"customer\":\"c\",\"items\":[]},]",
        "",
      };
      for (final String json : lenient) {
        assertEquals(json, "invoice file is not valid JSON", message(json));
      }
    }

    /** Test case: rejects broken json. */
    @Test
    public void rejectsBrokenJson() {
      assertEquals("invoice file is not valid JSON", message("[{\"id\": "));
    }

    /** Test case: rejects non object invoice. */
    @Test
    public void rejectsNonObjectInvoice() {
      assertEquals("invoice must be an object", message("[1]"));
    }
  }
}
