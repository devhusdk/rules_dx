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
  private SrcsManifest() {}

  /** Maps the absolute path of each listed source to the path as the manifest wrote it. */
  /* default */ static Map<Path, String> read(final Path manifest) throws IOException {
    final Map<Path, String> map = new ConcurrentHashMap<>();
    for (final String line : Files.readAllLines(manifest, StandardCharsets.UTF_8)) {
      if (line.isEmpty()) {
        continue;
      }
      final String exec = line.split("\t", -1)[0];
      map.put(Paths.get(exec).toAbsolutePath().normalize(), exec);
    }
    return map;
  }
}
