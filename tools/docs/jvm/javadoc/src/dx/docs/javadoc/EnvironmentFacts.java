package dx.docs.javadoc;

import com.sun.source.util.DocTrees;
import javax.lang.model.element.Element;
import javax.lang.model.util.Elements;
import javax.lang.model.util.Types;
import jdk.javadoc.doclet.DocletEnvironment;

/** Reads the compiler utilities off the doclet environment. */
final class EnvironmentFacts {
  private EnvironmentFacts() {}

  /** The element utilities. */
  /* default */ static Elements elementsOf(final DocletEnvironment environment) {
    return environment.getElementUtils();
  }

  /** The type utilities. */
  /* default */ static Types typesOf(final DocletEnvironment environment) {
    return environment.getTypeUtils();
  }

  /** The doc tree utilities. */
  /* default */ static DocTrees treesOf(final DocletEnvironment environment) {
    return environment.getDocTrees();
  }

  /** Whether the source wrote an element, as opposed to the compiler adding it. */
  /* default */ static boolean isExplicit(final Elements elements, final Element element) {
    return originOf(elements, element) == Elements.Origin.EXPLICIT;
  }

  private static Elements.Origin originOf(final Elements elements, final Element element) {
    return elements.getOrigin(element);
  }
}
