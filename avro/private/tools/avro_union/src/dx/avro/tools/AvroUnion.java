package dx.avro.tools;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import org.apache.avro.AvroRuntimeException;
import org.apache.avro.AvroTypeException;
import org.apache.avro.Schema;
import org.apache.avro.SchemaParseException;
import org.apache.avro.idl.IdlReader;

/** Writes every named type of the given .avsc and .avdl files once, as one union schema. */
public final class AvroUnion {
  private AvroUnion() {}

  /** Writes the union schema. */
  public static void main(final String[] args) throws IOException {
    List<Path> pending = Arrays.stream(args).skip(1).map(Paths::get).toList();
    if (pending.isEmpty()) {
      throw new IllegalArgumentException("usage: AvroUnion <out.avsc> <in.avsc|in.avdl>...");
    }
    final Map<String, Schema> known = Collections.synchronizedMap(new LinkedHashMap<>());
    while (!pending.isEmpty()) {
      pending = parseResolvable(pending, known);
    }
    final Schema union = Schema.createUnion(new ArrayList<>(known.values()));
    Files.writeString(Paths.get(args[0]), union.toString(), StandardCharsets.UTF_8);
  }

  private static List<Path> parseResolvable(
      final List<Path> pending, final Map<String, Schema> known) throws IOException {
    final List<Path> deferred = new ArrayList<>();
    AvroRuntimeException last = null;
    for (final Path input : pending) {
      final Map<String, Schema> parsed;
      try {
        parsed = parse(input, known);
      } catch (SchemaParseException | AvroTypeException e) {
        last = e;
        deferred.add(input);
        continue;
      }
      for (final Map.Entry<String, Schema> entry : parsed.entrySet()) {
        final Schema previous = known.putIfAbsent(entry.getKey(), entry.getValue());
        if (previous != null && !previous.equals(entry.getValue())) {
          throw new IllegalArgumentException(
              input + " redefines " + entry.getKey() + " differently from another schema");
        }
      }
    }
    if (deferred.size() == pending.size()) {
      throw last;
    }
    return deferred;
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
