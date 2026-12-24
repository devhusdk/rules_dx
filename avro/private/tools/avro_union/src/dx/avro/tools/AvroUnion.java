package dx.avro.tools;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Set;
import org.apache.avro.AvroRuntimeException;
import org.apache.avro.AvroTypeException;
import org.apache.avro.Schema;
import org.apache.avro.SchemaParseException;
import org.apache.avro.idl.IdlReader;

/**
 * Writes every named type of the given .avsc and .avdl files once, as one union schema. Types of
 * imported files are defined where a type uses them and are not branches of the union.
 */
public final class AvroUnion {
  private AvroUnion() {}

  /** Writes the union schema. */
  public static void main(final String[] args) throws IOException {
    final List<Path> own = new ArrayList<>();
    final List<Path> imports = new ArrayList<>();
    final Iterator<String> rest = Arrays.stream(args).skip(1).iterator();
    while (rest.hasNext()) {
      final String arg = rest.next();
      if (arg.equals("--import") && rest.hasNext()) {
        imports.add(Paths.get(rest.next()));
      } else {
        own.add(Paths.get(arg));
      }
    }
    if (own.isEmpty()) {
      throw new IllegalArgumentException(
          "usage: AvroUnion <out.avsc> <in.avsc|in.avdl>... [--import <in.avsc|in.avdl>]...");
    }
    final Map<String, Schema> known = Collections.synchronizedMap(new LinkedHashMap<>());
    parseAll(imports, known);
    final Set<String> imported = Set.copyOf(known.keySet());
    parseAll(own, known);
    final List<Schema> branches =
        known.entrySet().stream()
            .filter(entry -> !imported.contains(entry.getKey()))
            .map(Map.Entry::getValue)
            .toList();
    final Schema union =
        branches.isEmpty() ? Schema.create(Schema.Type.NULL) : Schema.createUnion(branches);
    Files.writeString(Paths.get(args[0]), union.toString(), StandardCharsets.UTF_8);
  }

  private static void parseAll(final List<Path> inputs, final Map<String, Schema> known)
      throws IOException {
    List<Path> pending = inputs;
    while (!pending.isEmpty()) {
      pending = parseResolvable(pending, known);
    }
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
