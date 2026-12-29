package cli;

import static org.junit.Assert.assertEquals;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.PrintStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.Map;
import org.junit.Rule;
import org.junit.Test;
import org.junit.rules.TemporaryFolder;

/** Tests for cli. */
public class CliTest {
  /** The temp. */
  @Rule public TemporaryFolder temp = new TemporaryFolder();

  /** The command that prints the grand total. */
  private static final String TOTAL = "total";

  /** The flag that names the invoice file. */
  private static final String FILE = "--file";

  /** One run's exit code and output. */
  private record Result(int exit, String out, String err) {
    static Result of(final Map<String, String> env, final String... args) {
      final boolean autoFlush = true;
      final ByteArrayOutputStream out = new ByteArrayOutputStream();
      final ByteArrayOutputStream err = new ByteArrayOutputStream();
      final int exit =
          Cli.run(
              List.of(args),
              env,
              new PrintStream(out, autoFlush, StandardCharsets.UTF_8),
              new PrintStream(err, autoFlush, StandardCharsets.UTF_8));
      return new Result(exit, text(out), text(err));
    }

    private static String text(final ByteArrayOutputStream bytes) {
      return bytes.toString(StandardCharsets.UTF_8).replace("\r\n", "\n");
    }
  }

  /** Test case: list reads the bundled invoices. */
  @Test
  public void listReadsTheBundledInvoices() {
    final Result result = Result.of(Map.of(), "list");
    assertEquals(Cli.SUCCESS, result.exit());
    assertEquals(
        "INV-1001 acme 2 items 51.00\nINV-1002 globex 1 items 11.00\nINV-1003 acme 1 items 6.00\n",
        result.out());
  }

  /** Test case: total and customers. */
  @Test
  public void totalAndCustomers() {
    final Result total = Result.of(Map.of(), TOTAL);
    assertEquals(Cli.SUCCESS, total.exit());
    assertEquals("total 68.00\n", total.out());
    final Result customers = Result.of(Map.of(), "customers");
    assertEquals(Cli.SUCCESS, customers.exit());
    assertEquals("acme 57.00\nglobex 11.00\n", customers.out());
  }

  /** Test case: show prints lines. */
  @Test
  public void showPrintsLines() {
    final Result result = Result.of(Map.of(), "show", "INV-1001");
    assertEquals(Cli.SUCCESS, result.exit());
    assertEquals(
        "bolt-m6 100 x 0.35 = 35.00\nwasher-m6 200 x 0.08 = 16.00\ntotal 51.00\n", result.out());
  }

  /** Test case: schema comes from the generated class. */
  @Test
  public void schemaComesFromTheGeneratedClass() {
    final Result result = Result.of(Map.of(), "schema");
    assertEquals(Cli.SUCCESS, result.exit());
    assertEquals("schema 3\n", result.out());
  }

  /** Test case: unknown invoice exits4. */
  @Test
  public void unknownInvoiceExits4() {
    final Result result = Result.of(Map.of(), "show", "INV-9");
    assertEquals(Cli.NOT_FOUND, result.exit());
    assertEquals("invoice: no invoice INV-9\n", result.err());
  }

  /** Test case: bad usage exits2. */
  @Test
  public void badUsageExits2() {
    assertEquals(Cli.USAGE, Result.of(Map.of()).exit());
    assertEquals(Cli.USAGE, Result.of(Map.of(), "sell").exit());
    assertEquals(Cli.USAGE, Result.of(Map.of(), "show").exit());
    assertEquals(Cli.USAGE, Result.of(Map.of(), FILE).exit());
  }

  /** Test case: file flag and env select the input. */
  @Test
  public void fileFlagAndEnvSelectTheInput() throws IOException {
    final Path file = temp.newFile("one.json").toPath();
    Files.writeString(
        file,
        "[{\"id\":\"X\",\"customer\":\"c\",\"items\":[{\"sku\":\"s\",\"quantity\":1,\"cents\":250}]}]");
    final Result flag = Result.of(Map.of(), FILE, file.toString(), TOTAL);
    assertEquals(Cli.SUCCESS, flag.exit());
    assertEquals("total 2.50\n", flag.out());
    final Result env = Result.of(Map.of("INVOICE_FILE", file.toString()), TOTAL);
    assertEquals(Cli.SUCCESS, env.exit());
    assertEquals("total 2.50\n", env.out());
  }

  /** Test case: relative file resolves against the invoking directory. */
  @Test
  public void relativeFileResolvesAgainstTheInvokingDirectory() throws IOException {
    final Path file = temp.newFile("rel.json").toPath();
    Files.writeString(file, "[]");
    final Map<String, String> env = Map.of("BUILD_WORKING_DIRECTORY", temp.getRoot().toString());
    final Result result = Result.of(env, FILE, "rel.json", TOTAL);
    assertEquals(Cli.SUCCESS, result.exit());
    assertEquals("total 0.00\n", result.out());
  }

  /** Test case: missing file exits3. */
  @Test
  public void missingFileExits3() {
    final Result result = Result.of(Map.of(), FILE, "/nonexistent/x.json", "list");
    assertEquals(Cli.BAD_FILE, result.exit());
    assertEquals("invoice: cannot read invoice file\n", result.err());
  }

  /** Test case: malformed file exits3. */
  @Test
  public void malformedFileExits3() throws IOException {
    final Path file = temp.newFile("bad.json").toPath();
    Files.writeString(
        file,
        "[{\"id\":\"X\",\"customer\":\"c\",\"items\":[{\"sku\":\"s\",\"quantity\":-4,\"cents\":1}]}]");
    final Result result = Result.of(Map.of(), FILE, file.toString(), "list");
    assertEquals(Cli.BAD_FILE, result.exit());
    assertEquals("invoice: quantity must be a whole number from 0 to 1000000\n", result.err());
  }
}
