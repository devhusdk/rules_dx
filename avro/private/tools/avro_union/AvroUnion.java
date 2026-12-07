package dx.avro.tools;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import org.apache.avro.Schema;
import org.apache.avro.SchemaParseException;
import org.apache.avro.idl.IdlReader;

/**
 * Writes every named type of the given .avsc and .avdl files once, as one union schema; .avdl
 * imports resolve relative to the importing file, as in the Avro IDL specification.
 */
public final class AvroUnion {
  private static final int MIN_ARGS = 2;

  private AvroUnion() {}

  /** Writes the union schema. */
  public static void main(final String[] args) throws IOException {
    if (args.length < MIN_ARGS) {
      System.err.println("usage: AvroUnion <out.avsc> <in.avsc|in.avdl>...");
      System.exit(2);
    }
    final Map<String, Schema> known = new LinkedHashMap<>();
    List<Path> pending = new ArrayList<>();
    for (int i = 1; i < args.length; i++) {
      pending.add(Paths.get(args[i]));
    }
    while (!pending.isEmpty()) {
      final List<Path> deferred = new ArrayList<>();
      SchemaParseException last = null;
      for (final Path input : pending) {
        try {
          known.putAll(parse(input, known));
        } catch (SchemaParseException e) {
          last = e;
          deferred.add(input);
        }
      }
      if (deferred.size() == pending.size()) {
        throw last;
      }
      pending = deferred;
    }
    final Schema union = Schema.createUnion(new ArrayList<>(known.values()));
    Files.writeString(Paths.get(args[0]), union.toString(), StandardCharsets.UTF_8);
  }

  private static Map<String, Schema> parse(final Path input, final Map<String, Schema> known)
      throws IOException {
    if (input.toString().endsWith(".avdl")) {
      return new IdlReader()
          .parse(
              Objects.requireNonNull(input.toAbsolutePath().getParent()).toUri(),
              Files.readString(input, StandardCharsets.UTF_8))
          .getNamedSchemas();
    }
    final Schema.Parser parser = new Schema.Parser();
    parser.addTypes(known.values());
    parser.parse(input.toFile());
    return parser.getTypes();
  }
}
