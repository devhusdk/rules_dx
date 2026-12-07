package cli;

import billing.BuildInfo;
import billing.Invoice;
import billing.InvoiceException;
import billing.InvoiceReader;
import billing.LineItem;
import billing.Totals;
import com.google.common.collect.ImmutableList;
import java.io.IOException;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.io.PrintStream;
import java.io.Reader;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.List;
import java.util.Map;
import java.util.Objects;

/** Command line front end for the invoice library. */
public final class Cli {
  /** Success. */
  public static final int SUCCESS = 0;

  /** Bad command line. */
  public static final int USAGE = 2;

  /** Unreadable or malformed invoice file. */
  public static final int BAD_FILE = 3;

  /** Unknown invoice id. */
  public static final int NOT_FOUND = 4;

  /** The usage text. */
  private static final String USAGE_TEXT =
      "usage: invoice [--file FILE] list | total | customers | schema | show ID";

  private Cli() {}

  /** Runs one command and returns its exit code. */
  @SuppressWarnings("AvoidObjectArrays") // mirrors main(String[])
  public static int run(
      final String[] args,
      final Map<String, String> env,
      final PrintStream out,
      final PrintStream err) {
    String file = env.get("INVOICE_FILE");
    int index = 0;
    if (args.length >= 2 && Objects.equals(args[0], "--file")) {
      file = args[1];
      index = 2;
    }
    if (index >= args.length) {
      err.println(USAGE_TEXT);
      return USAGE;
    }
    final String command = args[index];
    final int rest = args.length - index - 1;
    if (Objects.equals(command, "schema") && rest == 0) {
      out.println("schema " + BuildInfo.SCHEMA);
      return SUCCESS;
    }
    final boolean known =
        (rest == 0
                && (Objects.equals(command, "list")
                    || Objects.equals(command, "total")
                    || Objects.equals(command, "customers")))
            || (rest == 1 && Objects.equals(command, "show"));
    if (!known) {
      err.println(USAGE_TEXT);
      return USAGE;
    }
    final ImmutableList<Invoice> invoices;
    try {
      invoices = load(file, env.get("BUILD_WORKING_DIRECTORY"));
    } catch (IOException e) {
      err.println("invoice: cannot read invoice file");
      return BAD_FILE;
    } catch (InvoiceException e) {
      err.println("invoice: " + e.getMessage());
      return BAD_FILE;
    }
    return switch (command) {
      case "list" -> {
        for (final Invoice invoice : invoices) {
          out.println(
              invoice.id()
                  + " "
                  + invoice.customer()
                  + " "
                  + invoice.items().size()
                  + " items "
                  + Totals.money(invoice.total()));
        }
        yield SUCCESS;
      }
      case "total" -> {
        out.println("total " + Totals.money(Totals.all(invoices)));
        yield SUCCESS;
      }
      case "customers" -> {
        Totals.byCustomer(invoices)
            .forEach((customer, cents) -> out.println(customer + " " + Totals.money(cents)));
        yield SUCCESS;
      }
      default -> show(invoices, args[index + 1], out, err);
    };
  }

  private static int show(
      final List<Invoice> invoices,
      final String invoiceId,
      final PrintStream out,
      final PrintStream err) {
    for (final Invoice invoice : invoices) {
      if (invoice.id().equals(invoiceId)) {
        for (final LineItem item : invoice.items()) {
          out.println(
              item.sku()
                  + " "
                  + item.quantity()
                  + " x "
                  + Totals.money(item.cents())
                  + " = "
                  + Totals.money(item.total()));
        }
        out.println("total " + Totals.money(invoice.total()));
        return SUCCESS;
      }
    }
    err.println("invoice: no invoice " + invoiceId);
    return NOT_FOUND;
  }

  private static ImmutableList<Invoice> load(final String file, final String workingDir)
      throws IOException, InvoiceException {
    if (file == null) {
      return InvoiceReader.bundled();
    }
    Path path = Paths.get(file);
    if (!path.isAbsolute() && workingDir != null) {
      path = Paths.get(workingDir).resolve(path);
    }
    try (InputStream input = Files.newInputStream(path);
        Reader reader = new InputStreamReader(input, StandardCharsets.UTF_8)) {
      return InvoiceReader.read(reader);
    }
  }
}
