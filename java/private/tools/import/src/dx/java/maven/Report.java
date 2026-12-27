package dx.java.maven;

import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import java.io.IOException;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.util.List;

/** Writes every project as one JSON object. */
final class Report {
  private Report() {}

  static void write(
      final OutputStream stream, final List<Project> projects, final List<String> versions)
      throws IOException {
    final JsonArray all = new JsonArray();
    projects.stream().map(Project::json).forEach(all::add);
    final JsonArray sorted = new JsonArray();
    versions.forEach(sorted::add);
    final JsonObject output = new JsonObject();
    output.add("projects", all);
    output.add("versions", sorted);
    stream.write(output.toString().getBytes(StandardCharsets.UTF_8));
  }
}
