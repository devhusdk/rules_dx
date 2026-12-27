package dx.docs.javadoc;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/** Reads the srcs manifest, whose lines start with the path the record should name. */
final class SrcsManifest {
  /** The path the record names, by the absolute path of the source. */
  private final Map<Path, String> paths = new ConcurrentHashMap<>();

  private SrcsManifest() {}

  static SrcsManifest read(final Path manifest) throws IOException {
    final SrcsManifest read = new SrcsManifest();
    for (final String line : Files.readAllLines(manifest, StandardCharsets.UTF_8)) {
      if (line.isEmpty()) {
        continue;
      }
      final String exec = line.split("\t", -1)[0];
      read.paths.put(Paths.get(exec).toAbsolutePath().normalize(), exec);
    }
    return read;
  }

  /** Returns the path the record names for a source, or null when the manifest has none. */
  String recorded(final Path source) {
    return paths.get(source);
  }
}
