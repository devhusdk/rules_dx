package dx.docs.javadoc;

import com.google.common.collect.ImmutableSet;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Set;
import javax.lang.model.element.Element;
import javax.lang.model.element.ElementKind;
import javax.lang.model.element.Modifier;

/** Prints the modifiers of a declaration in the order the docs show them. */
final class Modifiers {
  /** The public modifier. */
  private static final String PUBLIC = "public";

  /** The protected modifier. */
  private static final String PROTECTED = "protected";

  /** The abstract modifier. */
  private static final String ABSTRACT = "abstract";

  /** The static modifier. */
  private static final String STATIC = "static";

  /** The final modifier. */
  private static final String FINAL = "final";

  /** The modifiers a type shows, in order. */
  private static final List<String> TYPE =
      List.of(PUBLIC, PROTECTED, ABSTRACT, STATIC, FINAL, "sealed", "non-sealed");

  /** The modifiers a method or constructor shows, in order. */
  /* default */ static final List<String> MEMBER =
      List.of(PUBLIC, PROTECTED, ABSTRACT, STATIC, FINAL, "default", "synchronized", "native");

  /** The modifiers a field shows, in order. */
  /* default */ static final List<String> FIELD =
      List.of(PUBLIC, PROTECTED, STATIC, FINAL, "transient", "volatile");

  /** The modifiers an interface member has without writing them. */
  private static final ImmutableSet<String> IMPLICIT = ImmutableSet.of(PUBLIC, ABSTRACT);

  private Modifiers() {}

  /** The modifiers of an element that are in {@code allowed}, each followed by a space. */
  /* default */ static String render(
      final Element element, final List<String> allowed, final boolean inInterface) {
    final Set<String> present = new HashSet<>();
    for (final Modifier modifier : Model.modifiersOf(element)) {
      present.add(modifier.toString());
    }
    final StringBuilder out = new StringBuilder();
    for (final String name : allowed) {
      if (present.contains(name) && !(inInterface && IMPLICIT.contains(name))) {
        out.append(name).append(' ');
      }
    }
    return out.toString();
  }

  /** The modifiers a type of the given kind shows. */
  /* default */ static List<String> allowedForType(final ElementKind kind) {
    final List<String> allowed = new ArrayList<>(TYPE);
    if (kind == ElementKind.INTERFACE || kind == ElementKind.ANNOTATION_TYPE) {
      allowed.remove(ABSTRACT);
      allowed.remove(STATIC);
    } else if (kind == ElementKind.ENUM || Model.isRecord(kind)) {
      allowed.remove(FINAL);
      allowed.remove(ABSTRACT);
      allowed.remove(STATIC);
    }
    return allowed;
  }
}
