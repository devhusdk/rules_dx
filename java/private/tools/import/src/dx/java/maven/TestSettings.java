package dx.java.maven;

import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import java.util.List;
import java.util.Objects;
import java.util.stream.Stream;
import org.apache.maven.model.Model;
import org.codehaus.plexus.util.xml.Xpp3Dom;

/** The JVM arguments, system properties and environment that one pom file gives its tests. */
final class TestSettings {
  /** The element that holds the JVM arguments. */
  private static final String ARG_LINE = "argLine";

  /** The JVM arguments of the unit tests. */
  private final JsonArray arguments = new JsonArray();

  /** The system properties of the unit tests. */
  private final JsonObject properties = new JsonObject();

  /** The environment of the unit tests. */
  private final JsonObject environment = new JsonObject();

  void read(final Model model, final Project project) {
    final List<Xpp3Dom> unit = Processors.bound(model, "maven-surefire-plugin").toList();
    final String property = model.getProperties().getProperty(ARG_LINE);
    if (property != null && unit.stream().noneMatch(one -> one.getChild(ARG_LINE) != null)) {
      split(property);
    }
    unit.forEach(this::unitTested);
    if (model.getBuild() != null) {
      model.getBuild().getPlugins().stream()
          .filter(plugin -> Objects.equals(plugin.getArtifactId(), "maven-failsafe-plugin"))
          .flatMap(Processors::configurations)
          .forEach(configuration -> integrationTested(configuration, project));
    }
    project.set("jvm_args", arguments);
    project.set("test_properties", properties);
    project.set("test_env", environment);
  }

  private void unitTested(final Xpp3Dom configuration) {
    final Xpp3Dom line = configuration.getChild(ARG_LINE);
    if (line != null && line.getValue() != null) {
      split(line.getValue());
    }
    entries(configuration, "systemPropertyVariables").forEach(entry -> put(properties, entry));
    entries(configuration, "environmentVariables").forEach(entry -> put(environment, entry));
  }

  private void split(final String line) {
    final String trimmed = line.trim();
    if (trimmed.contains("\"") || trimmed.contains("'")) {
      arguments.add(trimmed);
    } else if (!trimmed.isEmpty()) {
      Stream.of(trimmed.split("\\s+")).forEach(arguments::add);
    }
  }

  private static void put(final JsonObject map, final Xpp3Dom entry) {
    map.addProperty(entry.getName(), Objects.toString(entry.getValue(), ""));
  }

  private static void integrationTested(final Xpp3Dom configuration, final Project project) {
    final Xpp3Dom line = configuration.getChild(ARG_LINE);
    if (line != null && line.getValue() != null) {
      project.add("test_options", "failsafe argLine " + line.getValue().trim());
    }
    Stream.of("systemPropertyVariables", "environmentVariables")
        .forEach(
            map ->
                entries(configuration, map)
                    .forEach(
                        entry ->
                            project.add(
                                "test_options", "failsafe " + map + " " + entry.getName())));
  }

  private static Stream<Xpp3Dom> entries(final Xpp3Dom configuration, final String name) {
    final Xpp3Dom map = configuration.getChild(name);
    return map == null ? Stream.empty() : Stream.of(map.getChildren());
  }
}
