package dx.java.maven;

import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import com.google.gson.JsonPrimitive;
import java.util.ArrayList;
import java.util.List;

/** What one pom file declares, as the JSON that the importer reads. */
final class Project {
  /** The JSON object so far. */
  private final JsonObject content = new JsonObject();

  /** The version of every library added. */
  private final List<String> used = new ArrayList<>();

  private Project(final String file, final Boolean listed) {
    content.addProperty("file", file);
    content.addProperty("listed", listed);
  }

  static Project listed(final String file) {
    return new Project(file, Boolean.TRUE);
  }

  static Project unlisted(final String file) {
    return new Project(file, Boolean.FALSE);
  }

  static Project failed(final String file, final String message) {
    final Project project = listed(file);
    project.content.addProperty("error", String.valueOf(message));
    return project;
  }

  void add(final String list, final String value) {
    final JsonPrimitive element = new JsonPrimitive(value);
    final JsonArray values = array(content, list);
    if (!values.contains(element)) {
      values.add(element);
    }
  }

  void add(final String list, final Library library) {
    array(content, list).add(library.json());
    if (library.version() != null) {
      used.add(library.version());
    }
  }

  void profile(final String profile, final String library) {
    final String name = "profiles";
    if (!content.has(name)) {
      content.add(name, new JsonObject());
    }
    array(content.getAsJsonObject(name), profile).add(library);
  }

  JsonObject json() {
    return content;
  }

  List<String> versions() {
    return List.copyOf(used);
  }

  private static JsonArray array(final JsonObject object, final String name) {
    if (!object.has(name)) {
      object.add(name, new JsonArray());
    }
    return object.getAsJsonArray(name);
  }
}
