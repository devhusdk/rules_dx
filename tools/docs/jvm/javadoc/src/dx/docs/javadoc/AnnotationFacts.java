package dx.docs.javadoc;

import java.util.List;
import java.util.Map;
import javax.lang.model.element.AnnotationMirror;
import javax.lang.model.element.AnnotationValue;
import javax.lang.model.element.Element;
import javax.lang.model.element.ExecutableElement;
import javax.lang.model.type.DeclaredType;

/** Reads single facts off annotations. */
final class AnnotationFacts {
  private AnnotationFacts() {}

  /** The annotations written on an element. */
  /* default */ static List<? extends AnnotationMirror> annotationsOf(final Element element) {
    return element.getAnnotationMirrors();
  }

  /** The declaration of an annotation's type. */
  /* default */ static Element typeOf(final AnnotationMirror mirror) {
    return elementOf(mirror.getAnnotationType());
  }

  private static Element elementOf(final DeclaredType type) {
    return type.asElement();
  }

  /** The values written in an annotation. */
  /* default */ static Map<? extends ExecutableElement, ? extends AnnotationValue> valuesOf(
      final AnnotationMirror mirror) {
    return mirror.getElementValues();
  }

  /** The value an annotation value holds. */
  /* default */ static Object valueOf(final AnnotationValue value) {
    return value.getValue();
  }
}
