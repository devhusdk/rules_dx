package dx.java.maven;

import com.google.gson.JsonArray;
import java.util.Objects;
import java.util.stream.Stream;
import org.apache.maven.model.Model;
import org.codehaus.plexus.util.xml.Xpp3Dom;

/** The javac arguments that one pom file passes to its compiler plugin. */
final class CompilerSettings {
  /** The arguments in the order Maven passes them. */
  private final JsonArray options = new JsonArray();

  void read(final Model model, final Project project) {
    if (Objects.equals(model.getProperties().getProperty("maven.compiler.parameters"), "true")) {
      option("-parameters");
    }
    Processors.compiler(model).forEach(this::configured);
    project.set("options", options);
  }

  private void configured(final Xpp3Dom configuration) {
    if (flag(configuration, "parameters")) {
      option("-parameters");
    }
    if (flag(configuration, "enablePreview")) {
      option("--enable-preview");
    }
    final Xpp3Dom single = configuration.getChild("compilerArgument");
    if (single != null) {
      option(single.getValue());
    }
    final Xpp3Dom listed = configuration.getChild("compilerArgs");
    if (listed != null) {
      Stream.of(listed.getChildren()).map(Xpp3Dom::getValue).forEach(this::option);
    }
  }

  private void option(final String value) {
    if (value != null && !value.isBlank()) {
      options.add(value.trim());
    }
  }

  private static boolean flag(final Xpp3Dom configuration, final String name) {
    final Xpp3Dom child = configuration.getChild(name);
    return child != null && Objects.equals(child.getValue(), "true");
  }
}
