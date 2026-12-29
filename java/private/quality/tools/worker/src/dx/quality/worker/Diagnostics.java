package dx.quality.worker;

import java.io.IOException;
import java.io.InputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.Enumeration;
import java.util.List;
import java.util.Map;
import java.util.stream.Collectors;
import java.util.stream.Stream;
import java.util.zip.ZipEntry;
import java.util.zip.ZipFile;

/** The diagnostic log, source-jar extraction and scratch cleanup the compiler checkers share. */
public final class Diagnostics {
  private Diagnostics() {}

  /** One compiler diagnostic as written to the log. */
  public static final class Entry {
    /** The source file. */
    private final String filePath;

    /** The line number. */
    private final long lineNumber;

    /** The column number. */
    private final long columnNumber;

    /** The severity name. */
    private final String severityName;

    /** The diagnostic code. */
    private final String diagnosticCode;

    /** The diagnostic message. */
    private final String text;

    /** Creates an entry. */
    public Entry(
        final String filePath,
        final long lineNumber,
        final long columnNumber,
        final String severityName,
        final String diagnosticCode,
        final String text) {
      this.filePath = filePath;
      this.lineNumber = lineNumber;
      this.columnNumber = columnNumber;
      this.severityName = severityName;
      this.diagnosticCode = diagnosticCode;
      this.text = text;
    }

    /** Returns the source file. */
    public String file() {
      return filePath;
    }

    /** Returns the line number. */
    public long line() {
      return lineNumber;
    }

    /** Returns the column number. */
    public long column() {
      return columnNumber;
    }

    /** Returns the severity name. */
    public String severity() {
      return severityName;
    }

    /** Returns the diagnostic code. */
    public String code() {
      return diagnosticCode;
    }

    /** Returns the diagnostic message. */
    public String message() {
      return text;
    }
  }

  /** Orders entries by position, then code and message. */
  public static void sort(final List<Entry> entries) {
    entries.sort(
        Comparator.comparing(Entry::file)
            .thenComparingLong(Entry::line)
            .thenComparingLong(Entry::column)
            .thenComparing(Entry::code)
            .thenComparing(Entry::message));
  }

  /** Replaces temp extraction paths with their stable srcjar names. */
  public static String stable(final String message, final Map<String, String> names) {
    String result = message;
    for (final Map.Entry<String, String> name : names.entrySet()) {
      result = result.replace(name.getKey(), name.getValue());
    }
    return result;
  }

  /** Renders the JSON log for one tool. */
  public static String render(final String tool, final int exit, final List<Entry> entries) {
    return render(tool, exit, entries, List.of(), List.of());
  }

  /**
   * Renders the JSON log with the classpath jars no source names or that relocate a named package.
   */
  public static String render(
      final String tool,
      final int exit,
      final List<Entry> entries,
      final List<String> unnamedJars,
      final List<String> relocatedJars) {
    final StringBuilder out = new StringBuilder(128 + entries.size() * 160);
    out.append("{\"tool\":")
        .append(JsonText.quote(tool))
        .append(",\"exit\":")
        .append(exit)
        .append(",\"diagnostics\":[");
    boolean first = true;
    for (final Entry e : entries) {
      if (!first) {
        out.append(',');
      }
      first = false;
      out.append("{\"file\":")
          .append(JsonText.quote(e.file().replace('\\', '/')))
          .append(",\"line\":")
          .append(e.line())
          .append(",\"column\":")
          .append(e.column())
          .append(",\"severity\":")
          .append(JsonText.quote(e.severity()))
          .append(",\"code\":")
          .append(JsonText.quote(e.code()))
          .append(",\"message\":")
          .append(JsonText.quote(e.message()))
          .append('}');
    }
    out.append(']');
    appendJars(out, "unnamed_jars", unnamedJars);
    appendJars(out, "relocated_jars", relocatedJars);
    return out.append("}\n").toString();
  }

  private static void appendJars(
      final StringBuilder out, final String key, final List<String> jars) {
    if (!jars.isEmpty()) {
      out.append(",\"")
          .append(key)
          .append("\":[")
          .append(jars.stream().map(JsonText::quote).collect(Collectors.joining(",")))
          .append(']');
    }
  }

  /** Extracts the entries with one of {@code suffixes} and names each {@code srcjar!/entry}. */
  public static List<String> extract(
      final String srcjar,
      final Path target,
      final Map<String, String> names,
      final String... suffixes)
      throws IOException {
    final List<String> extracted = new ArrayList<>();
    try (ZipFile zip = new ZipFile(srcjar)) {
      final Enumeration<? extends ZipEntry> entries = zip.entries();
      while (entries.hasMoreElements()) {
        final ZipEntry entry = entries.nextElement();
        final String name = entry.getName();
        if (entry.isDirectory() || !endsWithAny(name, suffixes)) {
          continue;
        }
        final Path out = target.resolve(name).normalize();
        if (!out.startsWith(target)) {
          throw new IOException("source jar entry escapes its directory: " + name);
        }
        final Path parent = out.getParent();
        if (parent != null) {
          Files.createDirectories(parent);
        }
        try (InputStream input = zip.getInputStream(entry)) {
          Files.copy(input, out, StandardCopyOption.REPLACE_EXISTING);
        }
        extracted.add(out.toString());
        names.put(out.toString(), srcjar + "!/" + name);
      }
    }
    return extracted;
  }

  private static boolean endsWithAny(final String name, final String... suffixes) {
    for (final String suffix : suffixes) {
      if (name.endsWith(suffix)) {
        return true;
      }
    }
    return false;
  }

  /** Deletes a directory tree. */
  public static void delete(final Path root) throws IOException {
    try (Stream<Path> walk = Files.walk(root)) {
      for (final Path path : (Iterable<Path>) walk.sorted(Comparator.reverseOrder())::iterator) {
        Files.delete(path);
      }
    }
  }
}
