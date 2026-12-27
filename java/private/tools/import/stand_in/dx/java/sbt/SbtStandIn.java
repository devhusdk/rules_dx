package dx.java.sbt;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;

/** Plays the part of the sbt launcher in tests. */
public final class SbtStandIn {
  /** The file of the project that holds what sbt finds or prints. */
  private static final String ANSWER = "answer.json";

  /** The list of repositories that the user has. */
  private static final String REPOSITORIES = "repositories";

  /** The import script that dx adds to the global settings. */
  private static final String SCRIPT = "dx.import.sbt";

  private SbtStandIn() {}

  /**
   * Writes the answer of the project as the import script does.
   *
   * @param args the sbt command
   * @throws IOException when a file cannot be read or written
   */
  public static void main(final String[] args) throws IOException {
    final Path folder = Path.of("").toAbsolutePath();
    Files.createDirectories(folder.resolve("target"));
    final Path base = Path.of(System.getProperty("sbt.global.base"));
    if (!Files.exists(base.resolve(SCRIPT)) || !Files.exists(base.resolve(REPOSITORIES))) {
      throw new IOException("the global settings are missing");
    }
    final Path answer = folder.resolve(ANSWER);
    if (!Files.exists(answer)) {
      throw new IOException("broken\n[error] no luck");
    }
    final String text = Files.readString(answer, StandardCharsets.UTF_8);
    final Path out = Path.of(System.getProperty("dx.import.out"));
    Files.writeString(
        out.resolve("project-1.json"),
        text.replace("@folder@", folder.toString().replace('\\', '/')),
        StandardCharsets.UTF_8);
  }
}
