package dx.java.maven;

import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import java.util.List;

/** One library that a pom file names. */
final class Library {
  /** The JSON object so far. */
  private final JsonObject content = new JsonObject();

  /** The version, or null when nothing sets one. */
  private final String fixed;

  Library(final String group, final String artifact, final String version) {
    this.fixed = version;
    content.addProperty("group", group);
    content.addProperty("artifact", artifact);
    content.addProperty("version", version);
  }

  Library packaging(final String packaging) {
    content.addProperty("packaging", packaging);
    return this;
  }

  Library exclusions(final List<String> names) {
    final JsonArray exclusions = new JsonArray();
    names.forEach(exclusions::add);
    content.add("exclusions", exclusions);
    return this;
  }

  Library classifier(final String classifier) {
    content.addProperty("classifier", classifier);
    return this;
  }

  Library classpaths(final boolean runtime) {
    content.addProperty("runtime", runtime);
    content.addProperty("test_runtime", true);
    return this;
  }

  void place(final String file, final int line) {
    content.addProperty("file", file);
    content.addProperty("line", line);
  }

  JsonObject json() {
    return content;
  }

  String version() {
    return fixed;
  }
}
