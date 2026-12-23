package dx.quality.worker;

import java.io.File;
import java.io.IOException;
import java.nio.file.Path;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * The jars that the lines of one request name. Bazel gives digests with its inputs, but may leave
 * one empty, and lists an output by its unmapped path when the lines have mapped ones
 * (bazel-out/cfg/bin). A jar without a digest is hashed.
 */
final class InputJars {
  /**
   * What stands between the jars of a request line and around one in a compiler option. A jar's own
   * path may have these characters too.
   */
  private static final String SEPARATOR = "[\t ;:,=]";

  /** The start of a path that may be a jar's. */
  private static final Pattern BEFORE = Pattern.compile(SEPARATOR);

  /** The end of a path that may be a jar's. */
  private static final Pattern LAST = Pattern.compile("\\.jar(?=" + SEPARATOR + "|$)");

  /** The digest of each jar by its path. */
  private final Map<String, String> digests = new ConcurrentHashMap<>();

  InputJars(final Object inputs) {
    if (inputs instanceof List<?> files) {
      for (final Object file : files) {
        if (file instanceof Map<?, ?> input
            && input.get("path") instanceof String path
            && input.get("digest") instanceof String digest
            && !digest.isEmpty()) {
          this.digests.put(path, digest);
        }
      }
    }
  }

  /** Names the file to open instead of a jar. */
  @FunctionalInterface
  interface Opener {
    /** The path to open instead of {@code jar}, whose content has {@code digest}. */
    String open(String jar, String digest) throws IOException;
  }

  /** The request {@code line} with what {@code opener} returns for every jar file it names. */
  String replaced(final String line, final Opener opener) throws IOException {
    final StringBuilder replaced = new StringBuilder(line.length());
    final Matcher end = LAST.matcher(line);
    int done = 0;
    while (end.find()) {
      final int start = start(line, done, end.end());
      replaced.append(line, done, start);
      if (start < end.end()) {
        final String jar = line.substring(start, end.end());
        final String digest = digests.get(jar);
        replaced.append(opener.open(jar, digest == null ? JarCopies.sha256(Path.of(jar)) : digest));
      }
      done = end.end();
    }
    return replaced.append(line, done, line.length()).toString();
  }

  /** Where the longest path of a jar starts that ends at {@code end}, or {@code end} for none. */
  private int start(final String line, final int from, final int end) {
    if (isJar(line.substring(from, end))) {
      return from;
    }
    final Matcher separator = BEFORE.matcher(line).region(from, end);
    while (separator.find()) {
      if (isJar(line.substring(separator.end(), end))) {
        return separator.end();
      }
    }
    return end;
  }

  private boolean isJar(final String path) {
    // Why: Path.of throws on Windows for text that is no path, such as an option with a colon.
    return digests.containsKey(path) || new File(path).isFile();
  }
}
