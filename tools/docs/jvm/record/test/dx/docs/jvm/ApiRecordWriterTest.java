package dx.docs.jvm;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

import com.google.common.collect.ImmutableList;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.stream.Stream;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

/** Tests the JSON the record writer produces. */
class ApiRecordWriterTest {
  /** The language of every document. */
  private static final String LANGUAGE = "java";

  /** The tool of every document. */
  private static final String TOOL = "javadoc";

  /** The tool version of every document. */
  private static final String VERSION = "21";

  /** The qualified name of the symbol most tests write. */
  private static final String QUALIFIED = "a.X";

  /** The keys a symbol leaves out when it has no such part. */
  private static final ImmutableList<String> OPTIONAL_KEYS =
      ImmutableList.of("overload", "returns", "params", "member_of", "implements");

  private static ApiRecordWriter.Symbol type(final String qualified, final String doc) {
    return ApiRecordWriter.Symbol.builder(qualified, "class", "class X", doc, "a/X.java", 3)
        .withParams(List.of())
        .withImplements(List.of())
        .build();
  }

  private static String render(final ApiRecordWriter.Symbol... symbols) {
    return ApiRecordWriter.render(LANGUAGE, TOOL, VERSION, List.of(symbols));
  }

  @Test
  void escapesQuotesBackslashesControlsAndKeepsAstralCharacters() {
    final String json = render(type(QUALIFIED, "q\" b\\ n\n t\t c\u0001 😀"));
    assertTrue(json.contains("\"doc\":\"q\\\" b\\\\ n\\n t\\t c\\u0001 😀\""), json);
  }

  @Test
  void escapesLoneSurrogates() {
    final String json = render(type(QUALIFIED, "x\uD83Dy"));
    assertTrue(json.contains("x\\ud83dy"), json);
  }

  @Test
  void leavesOutOptionalKeys() {
    final String json = render(type(QUALIFIED, "d"));
    final List<String> present = OPTIONAL_KEYS.stream().filter(json::contains).toList();
    assertEquals(List.of(), present, json);
  }

  @Test
  void startsWithTheFormatAndLanguage() {
    final String json = render(type(QUALIFIED, "d"));
    assertTrue(json.startsWith("{\"format\":1,\"language\":\"java\""), json);
  }

  @Test
  void ordersSymbolsStablyWhateverTheInputOrder() {
    final ApiRecordWriter.Symbol first = type("a.A", "");
    final ApiRecordWriter.Symbol second = type("a.B", "");
    assertEquals(render(first, second), render(second, first));
  }

  @Test
  void writesTheDocument(@TempDir final Path dir) throws IOException {
    final Path out = dir.resolve("api.json");
    ApiRecordWriter.write(out, LANGUAGE, TOOL, VERSION, List.of(type(QUALIFIED, "d")));
    assertTrue(Files.readString(out, StandardCharsets.UTF_8).contains("\"qualified\":\"a.X\""));
  }

  @Test
  void leavesNoTemporaryFileBehind(@TempDir final Path dir) throws IOException {
    ApiRecordWriter.write(
        dir.resolve("api.json"), LANGUAGE, TOOL, VERSION, List.of(type(QUALIFIED, "d")));
    try (Stream<Path> names = Files.list(dir)) {
      assertEquals(1, names.count());
    }
  }
}
