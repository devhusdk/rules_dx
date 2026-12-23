package dx.quality.worker;

import java.nio.charset.StandardCharsets;
import java.nio.file.Path;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.function.UnaryOperator;

/** Names the jars of a request in output that names the copies a worker opened. */
final class OriginalPaths {
  /** How output names a path: as it is, in a JSON string, or as in a URI. */
  private static final List<UnaryOperator<String>> SPELLINGS =
      List.of(
          UnaryOperator.identity(),
          path -> path.replace("\\", "\\\\"),
          path -> path.replace('\\', '/'));

  /** The name of the directory of the copies, which output without a copy does not have. */
  private final String directory;

  /** The path each copy was last asked for as. */
  private final Map<Path, String> originals = new ConcurrentHashMap<>();

  OriginalPaths(final String directory) {
    this.directory = directory;
  }

  void put(final Path copy, final String original) {
    originals.put(copy, original);
  }

  /** The output {@code bytes} with the original path for every copy they name. */
  byte[] in(final byte[] bytes) {
    // Why: a tool may print bytes that are not UTF-8, and ISO 8859-1 keeps every byte.
    String result = new String(bytes, StandardCharsets.ISO_8859_1);
    if (originals.isEmpty() || !result.contains(directory)) {
      return bytes;
    }
    for (final Map.Entry<Path, String> entry : originals.entrySet()) {
      for (final UnaryOperator<String> spelling : SPELLINGS) {
        result =
            result.replace(
                read(spelling.apply(entry.getKey().toString())),
                read(spelling.apply(entry.getValue())));
      }
    }
    return result.getBytes(StandardCharsets.ISO_8859_1);
  }

  private static String read(final String path) {
    return new String(path.getBytes(StandardCharsets.UTF_8), StandardCharsets.ISO_8859_1);
  }
}
