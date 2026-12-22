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

  static List<? extends AnnotationMirror> annotationsOf(final Element element) {
    return element.getAnnotationMirrors();
  }

  static Element typeOf(final AnnotationMirror mirror) {
    return elementOf(mirror.getAnnotationType());
  }

  private static Element elementOf(final DeclaredType type) {
    return type.asElement();
  }

  static Map<? extends ExecutableElement, ? extends AnnotationValue> valuesOf(
      final AnnotationMirror mirror) {
    return mirror.getElementValues();
  }

  static Object valueOf(final AnnotationValue value) {
    return value.getValue();
  }
}
