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
  public static int run(
      final List<String> args,
      final Map<String, String> env,
      final PrintStream out,
      final PrintStream err) {
    final boolean hasFile = args.size() >= 2 && Objects.equals(args.get(0), "--file");
    final String file = hasFile ? args.get(1) : env.get("INVOICE_FILE");
    final List<String> command = args.subList(hasFile ? 2 : 0, args.size());
    if (command.equals(List.of("schema"))) {
      out.println("schema " + BuildInfo.SCHEMA);
      return SUCCESS;
    }
    if (!known(command)) {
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
    return execute(command, invoices, out, err);
  }

  private static int execute(
      final List<String> command,
      final List<Invoice> invoices,
      final PrintStream out,
      final PrintStream err) {
    return switch (command.get(0)) {
      case "list" -> list(invoices, out);
      case "total" -> {
        out.println("total " + Totals.money(Totals.all(invoices)));
        yield SUCCESS;
      }
      case "customers" -> {
        Totals.byCustomer(invoices)
            .forEach((customer, cents) -> out.println(customer + " " + Totals.money(cents)));
        yield SUCCESS;
      }
      default -> show(invoices, command.get(1), out, err);
    };
  }

  private static boolean known(final List<String> command) {
    return switch (command.size()) {
      case 1 -> List.of("list", "total", "customers").contains(command.get(0));
      case 2 -> Objects.equals(command.get(0), "show");
      default -> false;
    };
  }

  private static int list(final List<Invoice> invoices, final PrintStream out) {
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
    return SUCCESS;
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
