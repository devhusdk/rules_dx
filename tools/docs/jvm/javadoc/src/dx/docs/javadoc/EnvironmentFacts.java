package dx.docs.javadoc;

import com.sun.source.util.DocTrees;
import javax.lang.model.element.Element;
import javax.lang.model.util.Elements;
import javax.lang.model.util.Types;
import jdk.javadoc.doclet.DocletEnvironment;

/** Reads the compiler utilities off the doclet environment. */
final class EnvironmentFacts {
  private EnvironmentFacts() {}

  static Elements elementsOf(final DocletEnvironment environment) {
    return environment.getElementUtils();
  }

  static Types typesOf(final DocletEnvironment environment) {
    return environment.getTypeUtils();
  }

  static DocTrees treesOf(final DocletEnvironment environment) {
    return environment.getDocTrees();
  }

  static boolean isExplicit(final Elements elements, final Element element) {
    return originOf(elements, element) == Elements.Origin.EXPLICIT;
  }

  private static Elements.Origin originOf(final Elements elements, final Element element) {
    return elements.getOrigin(element);
  }
}
