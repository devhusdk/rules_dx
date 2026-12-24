package dx.avro.tools;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;

/**
 * Checks that AvroUnion merges shared imports, reads schemas in any order and rejects conflicting
 * type names.
 */
public final class AvroUnionTest {
  /** An Avro schema of record Point. */
  private static final String POINT =
      "{\"type\": \"record\", \"name\": \"Point\", \"namespace\": \"dx.t\","
          + " \"fields\": [{\"name\": \"x\", \"type\": \"int\"}]}";

  /** An Avro schema of a record that uses Point more than once. */
  private static final String TRAIL =
      "{\"type\": \"record\", \"name\": \"Trail\", \"namespace\": \"dx.t\","
          + " \"fields\": [{\"name\": \"last\", \"type\": [\"null\", \"Point\"]},"
          + " {\"name\": \"points\", \"type\": {\"type\": \"array\", \"items\": \"Point\"}}]}";

  /** An IDL protocol that imports Point. */
  private static final String RING =
      "@namespace(\"dx.t\") protocol Rings { import schema \"point.avsc\";"
          + " record Ring { Point center; } }";

  /** An IDL protocol that defines Point differently. */
  private static final String CLASH =
      "@namespace(\"dx.t\") protocol Clash { record Point { string label; } }";

  private AvroUnionTest() {}

  /** Runs the checks. */
  public static void main(final String[] args) throws IOException {
    final Path dir = Files.createTempDirectory("avro_union_test");
    final Path point = write(dir, "point.avsc", POINT);
    final Path ring = write(dir, "ring.avdl", RING);
    final Path trail = write(dir, "trail.avsc", TRAIL);
    final Path clash = write(dir, "clash.avdl", CLASH);

    final Path merged = dir.resolve("merged.avsc");
    AvroUnion.main(
        new String[] {merged.toString(), trail.toString(), point.toString(), ring.toString()});
    final String union = Files.readString(merged, StandardCharsets.UTF_8);
    if (union.indexOf("\"name\":\"Point\"") != union.lastIndexOf("\"name\":\"Point\"")) {
      throw new AssertionError("shared import written twice: " + union);
    }

    final String[] conflicting = {
      dir.resolve("clash.avsc").toString(), point.toString(), clash.toString()
    };
    try {
      AvroUnion.main(conflicting);
    } catch (IllegalArgumentException e) {
      if (!e.getMessage().contains("redefines dx.t.Point")) {
        throw new AssertionError("unexpected message: " + e.getMessage(), e);
      }
      return;
    }
    throw new AssertionError("conflicting dx.t.Point was accepted");
  }

  private static Path write(final Path dir, final String name, final String text)
      throws IOException {
    return Files.writeString(dir.resolve(name), text, StandardCharsets.UTF_8);
  }
}
