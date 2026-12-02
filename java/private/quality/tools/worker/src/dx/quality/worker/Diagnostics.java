package dx.quality.worker;

import java.io.IOException;
import java.io.InputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import java.util.Map;
import java.util.stream.Stream;
import java.util.zip.ZipEntry;
import java.util.zip.ZipFile;

/** The diagnostic log, source-jar extraction and scratch cleanup the compiler checkers share. */
public final class Diagnostics {
  private Diagnostics() {}

  /** One compiler diagnostic as written to the log. */
  public static final class Entry {
    private final String file;
    private final long line;
    private final long column;
    private final String severity;
    private final String code;
    private final String message;

    public Entry(
        String file, long line, long column, String severity, String code, String message) {
      this.file = file;
      this.line = line;
      this.column = column;
      this.severity = severity;
      this.code = code;
      this.message = message;
    }

    public String file() {
      return file;
    }

    public long line() {
      return line;
    }

    public long column() {
      return column;
    }

    public String severity() {
      return severity;
    }

    public String code() {
      return code;
    }

    public String message() {
      return message;
    }
  }

  /** Orders entries by position, then code and message. */
  public static void sort(List<Entry> entries) {
    entries.sort(
        Comparator.comparing(Entry::file)
            .thenComparingLong(Entry::line)
            .thenComparingLong(Entry::column)
            .thenComparing(Entry::code)
            .thenComparing(Entry::message));
  }

  /** Replaces temp extraction paths with their stable srcjar names. */
  public static String stable(String message, Map<String, String> names) {
    String result = message;
    for (Map.Entry<String, String> name : names.entrySet()) {
      result = result.replace(name.getKey(), name.getValue());
    }
    return result;
  }

  /** Renders the JSON log for one tool. */
  public static String render(String tool, int exit, List<Entry> entries) {
    StringBuilder out = new StringBuilder();
    out.append("{\"tool\":").append(Json.quote(tool)).append(",\"exit\":").append(exit);
    out.append(",\"diagnostics\":[");
    boolean first = true;
    for (Entry e : entries) {
      if (!first) {
        out.append(',');
      }
      first = false;
      out.append("{\"file\":").append(Json.quote(e.file().replace('\\', '/')));
      out.append(",\"line\":").append(e.line());
      out.append(",\"column\":").append(e.column());
      out.append(",\"severity\":").append(Json.quote(e.severity()));
      out.append(",\"code\":").append(Json.quote(e.code()));
      out.append(",\"message\":").append(Json.quote(e.message())).append('}');
    }
    return out.append("]}\n").toString();
  }

  /**
   * Extracts the source-jar entries ending in one of {@code suffixes} under {@code target}.
   *
   * <p>Records each extracted path in {@code names} as {@code srcjar!/entry}.
   */
  public static List<String> extract(
      String srcjar, Path target, Map<String, String> names, String... suffixes)
      throws IOException {
    List<String> extracted = new ArrayList<>();
    try (ZipFile zip = new ZipFile(srcjar)) {
      var entries = zip.entries();
      while (entries.hasMoreElements()) {
        ZipEntry entry = entries.nextElement();
        String name = entry.getName();
        if (entry.isDirectory() || !endsWithAny(name, suffixes)) {
          continue;
        }
        Path out = target.resolve(name).normalize();
        if (!out.startsWith(target)) {
          throw new IOException("source jar entry escapes its directory: " + name);
        }
        Path parent = out.getParent();
        if (parent != null) {
          Files.createDirectories(parent);
        }
        try (InputStream in = zip.getInputStream(entry)) {
          Files.copy(in, out, StandardCopyOption.REPLACE_EXISTING);
        }
        extracted.add(out.toString());
        names.put(out.toString(), srcjar + "!/" + name);
      }
    }
    return extracted;
  }

  private static boolean endsWithAny(String name, String[] suffixes) {
    for (String suffix : suffixes) {
      if (name.endsWith(suffix)) {
        return true;
      }
    }
    return false;
  }

  /** Deletes a directory tree. */
  public static void delete(Path root) throws IOException {
    try (Stream<Path> walk = Files.walk(root)) {
      for (Path path : (Iterable<Path>) walk.sorted(Comparator.reverseOrder())::iterator) {
        Files.delete(path);
      }
    }
  }
}
