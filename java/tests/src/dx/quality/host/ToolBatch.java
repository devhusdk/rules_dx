package dx.quality.host;

import dx.quality.worker.JsonText;
import java.io.ByteArrayOutputStream;
import java.io.FileDescriptor;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.OutputStreamWriter;
import java.io.Reader;
import java.io.Writer;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;

/** Runs JVM tools one after another in this JVM, so that a test starts one JVM for all of them. */
public final class ToolBatch {
  private ToolBatch() {}

  /**
   * Runs the calls in the file the argument names, each a JSON object with the tool's {@code
   * entry}, {@code classpath} and {@code args}, and prints one JSON line for each.
   */
  public static void main(final String... args) throws IOException {
    try (Reader calls = Files.newBufferedReader(Path.of(args[0]));
        Writer answers =
            new OutputStreamWriter(
                new FileOutputStream(FileDescriptor.out), StandardCharsets.UTF_8)) {
      for (Object call = JsonText.read(calls); call != null; call = JsonText.read(calls)) {
        if (!(call instanceof Map<?, ?> fields)) {
          throw new IOException("call is not a JSON object: " + call);
        }
        answers.write(answer(fields));
        answers.flush();
      }
    }
    System.exit(0);
  }

  private static String answer(final Map<?, ?> call) throws IOException {
    final ByteArrayOutputStream stdout = new ByteArrayOutputStream();
    final ByteArrayOutputStream stderr = new ByteArrayOutputStream();
    final int code =
        HostedTool.of(String.valueOf(call.get("entry")), texts(call.get("classpath")))
            .run(texts(call.get("args")), System.getProperty("user.dir"), stdout, stderr);
    return "{\"code\":"
        + code
        + ",\"stdout\":"
        + JsonText.quote(stdout.toString(StandardCharsets.UTF_8))
        + ",\"stderr\":"
        + JsonText.quote(stderr.toString(StandardCharsets.UTF_8))
        + "}\n";
  }

  private static List<String> texts(final Object value) throws IOException {
    if (!(value instanceof List<?> items)) {
      throw new IOException("not a JSON array: " + value);
    }
    final List<String> texts = new ArrayList<>();
    for (final Object item : items) {
      texts.add(String.valueOf(item));
    }
    return texts;
  }
}
