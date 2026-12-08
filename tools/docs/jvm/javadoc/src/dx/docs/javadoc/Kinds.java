package dx.docs.javadoc;

import javax.lang.model.element.Element;
import javax.lang.model.element.ElementKind;
import javax.lang.model.element.Modifier;
import javax.lang.model.element.VariableElement;

/** Names the kind of a declaration for the record and for signatures. */
final class Kinds {
  private Kinds() {}

  /** The kind a type is recorded as. */
  /* default */ static String ofType(final Element element) {
    final ElementKind kind = Model.kindOf(element);
    return switch (kind) {
      case INTERFACE -> "interface";
      case ENUM -> "enum";
      case ANNOTATION_TYPE -> "annotation";
      default -> Model.isRecord(kind) ? "record" : "class";
    };
  }

  /** The keyword that introduces a type of the given kind. */
  /* default */ static String keyword(final ElementKind kind) {
    return switch (kind) {
      case INTERFACE -> "interface";
      case ENUM -> "enum";
      case ANNOTATION_TYPE -> "@interface";
      default -> Model.isRecord(kind) ? "record" : "class";
    };
  }

  /** The kind a method or constructor is recorded as. */
  /* default */ static String ofExecutable(final Element element) {
    return Model.isKind(element, ElementKind.CONSTRUCTOR) ? "constructor" : "method";
  }

  /** The kind a field or enum constant is recorded as. */
  /* default */ static String ofField(final VariableElement element) {
    if (Model.isKind(element, ElementKind.ENUM_CONSTANT)) {
      return "enum_constant";
    }
    return isConstant(element) ? "constant" : "field";
  }

  /** Whether a field is a static final with a compile-time value. */
  /* default */ static boolean isConstant(final VariableElement element) {
    return Model.modifiersOf(element).contains(Modifier.STATIC)
        && Model.modifiersOf(element).contains(Modifier.FINAL)
        && element.getConstantValue() != null;
  }

  /** Whether a kind is an interface or annotation type. */
  /* default */ static boolean isInterface(final ElementKind kind) {
    return kind == ElementKind.INTERFACE;
  }

  /** Whether an element is public, or a member of an interface. */
  /* default */ static boolean isPublic(final Element element) {
    return Model.modifiersOf(element).contains(Modifier.PUBLIC)
        || (Model.enclosingOf(element) != null
            && Model.enclosingKindOf(element) == ElementKind.INTERFACE);
  }
}
