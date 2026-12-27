package dx.java.maven;

import org.apache.maven.model.Dependency;
import org.apache.maven.model.Model;
import org.apache.maven.model.Parent;

/** Names libraries by group and artifact. */
final class Names {
  private Names() {}

  static String of(final Model model) {
    final Parent parent = model.getParent();
    final String group =
        model.getGroupId() == null && parent != null ? parent.getGroupId() : model.getGroupId();
    return group + ":" + model.getArtifactId();
  }

  static String of(final Dependency dependency) {
    return dependency.getGroupId() + ":" + dependency.getArtifactId();
  }
}
