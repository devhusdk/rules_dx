package billing;

import com.google.common.collect.ImmutableList;
import com.google.gson.Gson;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.Strictness;
import com.google.gson.stream.JsonReader;
import java.io.IOException;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.io.Reader;
import java.math.BigDecimal;
import java.nio.charset.StandardCharsets;
import java.util.Objects;

/** Reads invoices from JSON. */
public final class InvoiceReader {
  /** Largest accepted quantity or unit price. */
  public static final int MAX = 1_000_000;

  /** The bundled. */
  private static final String BUNDLED_PATH = "/billing/invoices.json";

  /** The gson. */
  private static final Gson GSON = new Gson();

  private InvoiceReader() {}

  /** Reads the invoices packaged with this library. */
  public static ImmutableList<Invoice> bundled() throws InvoiceException, IOException {
    return fromResource(BUNDLED_PATH);
  }

  /** Reads the invoices stored in a classpath resource. */
  public static ImmutableList<Invoice> fromResource(final String resource)
      throws InvoiceException, IOException {
    try (InputStream input = InvoiceReader.class.getResourceAsStream(resource)) {
      if (input == null) {
        throw new IOException("missing resource " + resource);
      }
      return read(new InputStreamReader(input, StandardCharsets.UTF_8));
    }
  }

  /** Parses a JSON array of invoices. */
  public static ImmutableList<Invoice> read(final Reader reader) throws InvoiceException {
    final JsonElement root = parse(reader);
    if (!root.isJsonArray()) {
      throw new InvoiceException("invoice file must hold an array");
    }
    final ImmutableList.Builder<Invoice> invoices = ImmutableList.builder();
    for (final JsonElement element : root.getAsJsonArray()) {
      invoices.add(invoice(object(element, "invoice")));
    }
    return invoices.build();
  }

  private static JsonElement parse(final Reader reader) throws InvoiceException {
    try (JsonReader json = new JsonReader(reader)) {
      json.setStrictness(Strictness.STRICT);
      final JsonElement root = GSON.getAdapter(JsonElement.class).read(json);
      Objects.requireNonNull(json.peek());
      return root;
    } catch (IOException e) {
      throw new InvoiceException("invoice file is not valid JSON", e);
    }
  }

  private static Invoice invoice(final JsonObject json) throws InvoiceException {
    final ImmutableList.Builder<LineItem> items = ImmutableList.builder();
    final JsonElement lines = json.get("items");
    if (lines == null || !lines.isJsonArray()) {
      throw new InvoiceException("items must be an array");
    }
    for (final JsonElement line : lines.getAsJsonArray()) {
      items.add(lineItem(object(line, "item")));
    }
    try {
      return new Invoice(text(json, "id"), text(json, "customer"), items.build());
    } catch (IllegalArgumentException e) {
      throw new InvoiceException(e.getMessage(), e);
    }
  }

  private static LineItem lineItem(final JsonObject item) throws InvoiceException {
    return new LineItem(text(item, "sku"), whole(item, "quantity"), whole(item, "cents"));
  }

  private static JsonObject object(final JsonElement element, final String what)
      throws InvoiceException {
    if (!element.isJsonObject()) {
      throw new InvoiceException(what + " must be an object");
    }
    return element.getAsJsonObject();
  }

  private static String text(final JsonObject json, final String key) throws InvoiceException {
    final JsonElement value = json.get(key);
    if (value == null || !value.isJsonPrimitive() || !value.getAsJsonPrimitive().isString()) {
      throw new InvoiceException(key + " must be a string");
    }
    return value.getAsString();
  }

  private static BigDecimal number(final JsonObject json, final String key)
      throws InvoiceException {
    final JsonElement value = json.get(key);
    if (value == null || !value.isJsonPrimitive() || !value.getAsJsonPrimitive().isNumber()) {
      throw new InvoiceException(key + " must be a number");
    }
    return value.getAsBigDecimal();
  }

  private static int whole(final JsonObject json, final String key) throws InvoiceException {
    final BigDecimal number = number(json, key);
    try {
      final int whole = number.intValueExact();
      if (whole >= 0 && whole <= MAX) {
        return whole;
      }
    } catch (ArithmeticException e) {
      throw new InvoiceException(key + " must be a whole number from 0 to " + MAX, e);
    }
    throw new InvoiceException(key + " must be a whole number from 0 to " + MAX);
  }
}
