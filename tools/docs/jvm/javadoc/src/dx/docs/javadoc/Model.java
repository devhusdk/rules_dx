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

  static ElementKind kindOf(final Element element) {
    return element.getKind();
  }

  static TypeKind kindOf(final TypeMirror mirror) {
    return mirror.getKind();
  }

  static Set<Modifier> modifiersOf(final Element element) {
    return element.getModifiers();
  }

  static Element enclosingOf(final Element element) {
    return element.getEnclosingElement();
  }

  static ElementKind enclosingKindOf(final Element element) {
    return kindOf(enclosingOf(element));
  }

  static String simpleName(final Element element) {
    return String.valueOf(element.getSimpleName());
  }

  static String qualifiedName(final TypeElement element) {
    return String.valueOf(element.getQualifiedName());
  }

  static boolean isKind(final Element element, final ElementKind kind) {
    return kindOf(element) == kind;
  }

  static boolean isKind(final TypeMirror mirror, final TypeKind kind) {
    return kindOf(mirror) == kind;
  }

  static boolean isRecord(final ElementKind kind) {
    return kind.name().equals(RECORD);
  }
}
