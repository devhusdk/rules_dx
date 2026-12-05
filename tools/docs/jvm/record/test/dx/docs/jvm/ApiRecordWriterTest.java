package dx.docs.jvm;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.Optional;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

class ApiRecordWriterTest {
  private static ApiRecordWriter.Symbol type(final String qualified, final String doc) {
    return new ApiRecordWriter.Symbol(
        qualified, null, "class", "class X", doc, List.of(), null, "a/X.java", 3, null, List.of());
  }

  @Test
  void escapesQuotesBackslashesControlsAndKeepsAstralCharacters() {
    final String json =
        ApiRecordWriter.render(
            "java", "javadoc", "21", List.of(type("a.X", "q\" b\\ n\n t\t c\u0001 😀")));
    assertTrue(json.contains("\"doc\":\"q\\\" b\\\\ n\\n t\\t c\\u0001 😀\""), json);
  }

  @Test
  void escapesLoneSurrogates() {
    final String json =
        ApiRecordWriter.render("java", "javadoc", "21", List.of(type("a.X", "x\uD83Dy")));
    assertTrue(json.contains("x\\ud83dy"), json);
  }

  @Test
  void leavesOutOptionalKeys() {
    final String json = ApiRecordWriter.render("java", "javadoc", "21", List.of(type("a.X", "d")));
    assertFalse(json.contains("overload"), json);
    assertFalse(json.contains("returns"), json);
    assertFalse(json.contains("params"), json);
    assertFalse(json.contains("member_of"), json);
    assertFalse(json.contains("implements"), json);
    assertTrue(json.startsWith("{\"format\":1,\"language\":\"java\""), json);
  }

  @Test
  void optionalsRenderLikeNulls() {
    final ApiRecordWriter.Symbol absent =
        ApiRecordWriter.Symbol.ofOptionals(
            "a.X",
            Optional.empty(),
            "class",
            "class X",
            "d",
            Optional.empty(),
            Optional.empty(),
            "a/X.java",
            3,
            Optional.empty(),
            List.of());
    assertEquals(
        ApiRecordWriter.render("java", "javadoc", "21", List.of(type("a.X", "d"))),
        ApiRecordWriter.render("java", "javadoc", "21", List.of(absent)));
    final ApiRecordWriter.Symbol present =
        ApiRecordWriter.Symbol.ofOptionals(
            "a.X.m",
            Optional.of(List.of("int")),
            "method",
            "int m(int a)",
            "doc",
            Optional.of(List.of(new ApiRecordWriter.Param("a", "int", "the a"))),
            Optional.of(new ApiRecordWriter.Returns("int", "the result")),
            "a/X.java",
            9,
            Optional.of("a.X"),
            List.of());
    final String json = ApiRecordWriter.render("java", "javadoc", "21", List.of(present));
    assertTrue(json.contains("\"overload\":[\"int\"]"), json);
    assertTrue(json.contains("\"returns\":{\"type\":\"int\",\"doc\":\"the result\"}"), json);
    assertTrue(json.contains("\"member_of\":\"a.X\""), json);
  }

  @Test
  void writesMethodFields() {
    final ApiRecordWriter.Symbol method =
        new ApiRecordWriter.Symbol(
            "a.X.m",
            List.of("int", "String[]"),
            "method",
            "int m(int a, String... b)",
            "doc",
            List.of(new ApiRecordWriter.Param("a", "int", "the a")),
            new ApiRecordWriter.Returns("int", "the result"),
            "a/X.java",
            9,
            "a.X",
            List.of("a.Y"));
    final String json = ApiRecordWriter.render("java", "javadoc", "21", List.of(method));
    assertTrue(json.contains("\"overload\":[\"int\",\"String[]\"]"), json);
    assertTrue(json.contains("\"params\":[{\"name\":\"a\",\"type\":\"int\",\"doc\":\"the a\"}]"));
    assertTrue(json.contains("\"returns\":{\"type\":\"int\",\"doc\":\"the result\"}"));
    assertTrue(json.contains("\"line\":9,\"member_of\":\"a.X\",\"implements\":[\"a.Y\"]"), json);
  }

  @Test
  void writesTheReceiverOfAnExtensionPropertyAndOrdersByIt() {
    final ApiRecordWriter.Symbol circle = receiverProperty("Circle");
    final ApiRecordWriter.Symbol square = receiverProperty("Square");
    final String json = ApiRecordWriter.render("kotlin", "dokka", "2.2.0", List.of(square, circle));
    assertTrue(json.contains("\"receiver\":\"Circle\",\"kind\":\"property\""), json);
    assertTrue(json.indexOf("\"Circle\"") < json.indexOf("\"Square\""), json);
  }

  private static ApiRecordWriter.Symbol receiverProperty(final String receiver) {
    return new ApiRecordWriter.Symbol(
        "a.area",
        null,
        "property",
        "val area: Double",
        "",
        null,
        null,
        "a/X.kt",
        4,
        "a",
        List.of(),
        receiver);
  }

  @Test
  void ordersSymbolsStablyWhateverTheInputOrder() {
    final ApiRecordWriter.Symbol a = type("a.A", "");
    final ApiRecordWriter.Symbol b = type("a.B", "");
    assertEquals(
        ApiRecordWriter.render("java", "javadoc", "21", List.of(a, b)),
        ApiRecordWriter.render("java", "javadoc", "21", List.of(b, a)));
  }

  @Test
  void writesAtomically(@TempDir final Path dir) throws IOException {
    final Path out = dir.resolve("api.json");
    ApiRecordWriter.write(out, "java", "javadoc", "21", List.of(type("a.X", "d")));
    assertTrue(Files.readString(out, StandardCharsets.UTF_8).contains("\"qualified\":\"a.X\""));
    try (var names = Files.list(dir)) {
      assertEquals(1, names.count());
    }
  }
}
