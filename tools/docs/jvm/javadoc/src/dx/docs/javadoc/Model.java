package dx.docs.javadoc;

import java.util.Set;
import javax.lang.model.element.Element;
import javax.lang.model.element.ElementKind;
import javax.lang.model.element.Modifier;
import javax.lang.model.element.TypeElement;
import javax.lang.model.type.TypeKind;
import javax.lang.model.type.TypeMirror;

/** Reads single facts off language-model elements and types. */
final class Model {
  /** The name of the record kind, which older source levels do not have as a constant. */
  private static final String RECORD = "RECORD";

  private Model() {}

  /** The kind of an element. */
  /* default */ static ElementKind kindOf(final Element element) {
    return element.getKind();
  }

  /** The kind of a type. */
  /* default */ static TypeKind kindOf(final TypeMirror mirror) {
    return mirror.getKind();
  }

  /** The modifiers written on an element. */
  /* default */ static Set<Modifier> modifiersOf(final Element element) {
    return element.getModifiers();
  }

  /** The element that directly contains an element. */
  /* default */ static Element enclosingOf(final Element element) {
    return element.getEnclosingElement();
  }

  /** The kind of the element that directly contains an element. */
  /* default */ static ElementKind enclosingKindOf(final Element element) {
    return kindOf(enclosingOf(element));
  }

  /** The simple name of an element. */
  /* default */ static String simpleName(final Element element) {
    return String.valueOf(element.getSimpleName());
  }

  /** The qualified name of a type. */
  /* default */ static String qualifiedName(final TypeElement element) {
    return String.valueOf(element.getQualifiedName());
  }

  /** Whether an element is of the given kind. */
  /* default */ static boolean isKind(final Element element, final ElementKind kind) {
    return kindOf(element) == kind;
  }

  /** Whether a type is of the given kind. */
  /* default */ static boolean isKind(final TypeMirror mirror, final TypeKind kind) {
    return kindOf(mirror) == kind;
  }

  /** Whether a kind is the record kind. */
  /* default */ static boolean isRecord(final ElementKind kind) {
    return kind.name().equals(RECORD);
  }
}
