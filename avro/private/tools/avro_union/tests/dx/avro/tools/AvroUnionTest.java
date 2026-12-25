package dx.avro.tools;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import org.apache.avro.Schema;

/**
 * Checks that AvroUnion merges shared imports, reads schemas in any order, leaves imported types
 * out of the union and rejects conflicting type names.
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

    checkImports(dir, point, ring, trail);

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

  private static void checkImports(
      final Path dir, final Path point, final Path ring, final Path trail) throws IOException {
    final Path importing = dir.resolve("importing.avsc");
    AvroUnion.main(
        new String[] {
          importing.toString(), ring.toString(), trail.toString(), "--import", point.toString()
        });
    final List<String> branches =
        new Schema.Parser()
            .parse(importing.toFile()).getTypes().stream().map(Schema::getFullName).toList();
    if (!branches.equals(List.of("dx.t.Ring", "dx.t.Trail"))) {
      throw new AssertionError("unexpected branches: " + branches);
    }

    final Path empty = dir.resolve("empty.avsc");
    AvroUnion.main(new String[] {empty.toString(), point.toString(), "--import", point.toString()});
    if (new Schema.Parser().parse(empty.toFile()).getType() != Schema.Type.NULL) {
      throw new AssertionError("a file that only imports has types of its own");
    }
  }

  private static Path write(final Path dir, final String name, final String text)
      throws IOException {
    return Files.writeString(dir.resolve(name), text, StandardCharsets.UTF_8);
  }
}
