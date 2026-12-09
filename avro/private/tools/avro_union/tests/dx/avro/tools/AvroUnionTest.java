package dx.avro.tools;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;

/** Checks that AvroUnion merges shared imports and rejects conflicting type names. */
public final class AvroUnionTest {
  /** An Avro schema of record Point. */
  private static final String POINT =
      "{\"type\": \"record\", \"name\": \"Point\", \"namespace\": \"dx.t\","
          + " \"fields\": [{\"name\": \"x\", \"type\": \"int\"}]}";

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
    final Path clash = write(dir, "clash.avdl", CLASH);

    final Path merged = dir.resolve("merged.avsc");
    AvroUnion.main(new String[] {merged.toString(), point.toString(), ring.toString()});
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
