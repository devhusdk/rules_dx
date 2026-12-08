package dx.docs.jvm;

import static org.junit.jupiter.api.Assertions.assertTrue;

import java.util.List;
import org.junit.jupiter.api.Test;

/** Tests the optional parts of a symbol in the JSON the record writer produces. */
class ApiRecordWriterFieldsTest {
  /** The qualified name of the owner of the method. */
  private static final String OWNER = "a.X";

  private static String methodJson() {
    final ApiRecordWriter.Symbol method =
        ApiRecordWriter.Symbol.builder(
                "a.X.m", "method", "int m(int a, String... b)", "doc", "a/X.java", 9)
            .withOverload(List.of("int", "String[]"))
            .withParams(List.of(new ApiRecordWriter.Param("a", "int", "the a")))
            .withReturns(new ApiRecordWriter.Returns("int", "the result"))
            .withMemberOf(OWNER)
            .withImplements(List.of("a.Y"))
            .build();
    return ApiRecordWriter.render("java", "javadoc", "21", List.of(method));
  }

  @Test
  void writesTheOverload() {
    assertTrue(methodJson().contains("\"overload\":[\"int\",\"String[]\"]"), methodJson());
  }

  @Test
  void writesTheParams() {
    assertTrue(
        methodJson().contains("\"params\":[{\"name\":\"a\",\"type\":\"int\",\"doc\":\"the a\"}]"));
  }

  @Test
  void writesTheReturns() {
    assertTrue(methodJson().contains("\"returns\":{\"type\":\"int\",\"doc\":\"the result\"}"));
  }

  @Test
  void writesTheOwnerAndSupertypes() {
    assertTrue(
        methodJson().contains("\"line\":9,\"member_of\":\"a.X\",\"implements\":[\"a.Y\"]"),
        methodJson());
  }

  private static String receiverJson() {
    return ApiRecordWriter.render(
        "kotlin",
        "dokka",
        "2.2.0",
        List.of(receiverProperty("Square"), receiverProperty("Circle")));
  }

  @Test
  void writesTheReceiverOfAnExtensionProperty() {
    assertTrue(
        receiverJson().contains("\"receiver\":\"Circle\",\"kind\":\"property\""), receiverJson());
  }

  @Test
  void ordersExtensionPropertiesByReceiver() {
    final String json = receiverJson();
    assertTrue(json.indexOf("\"Circle\"") < json.indexOf("\"Square\""), json);
  }

  private static ApiRecordWriter.Symbol receiverProperty(final String receiver) {
    return ApiRecordWriter.Symbol.builder("a.area", "property", "val area: Double", "", "a/X.kt", 4)
        .withMemberOf("a")
        .withImplements(List.of())
        .withReceiver(receiver)
        .build();
  }
}
