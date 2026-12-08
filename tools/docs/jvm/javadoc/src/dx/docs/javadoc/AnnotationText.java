package dx.docs.javadoc;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import javax.lang.model.element.AnnotationMirror;
import javax.lang.model.element.AnnotationValue;
import javax.lang.model.element.Element;
import javax.lang.model.element.ExecutableElement;
import javax.lang.model.element.TypeElement;
import javax.lang.model.element.VariableElement;
import javax.lang.model.type.TypeMirror;

/** Prints the documented annotations of an element as source text. */
final class AnnotationText {
  /** The meta-annotation that puts an annotation into the generated docs. */
  private static final String DOCUMENTED_NAME = "java.lang.annotation.Documented";

  /** The name an annotation member has when it is the only one written. */
  private static final String VALUE_NAME = "value";

  private AnnotationText() {}

  /** Each documented annotation of an element, followed by a space. */
  /* default */ static String documented(final Element element) {
    final StringBuilder out = new StringBuilder();
    for (final AnnotationMirror mirror : AnnotationFacts.annotationsOf(element)) {
      if (isDocumented(mirror)) {
        out.append(text(mirror)).append(' ');
      }
    }
    return out.toString();
  }

  private static boolean isDocumented(final AnnotationMirror mirror) {
    for (final AnnotationMirror meta :
        AnnotationFacts.annotationsOf(AnnotationFacts.typeOf(mirror))) {
      if (DOCUMENTED_NAME.equals(Model.qualifiedName((TypeElement) AnnotationFacts.typeOf(meta)))) {
        return true;
      }
    }
    return false;
  }

  private static String text(final AnnotationMirror mirror) {
    final StringBuilder out =
        new StringBuilder("@").append(Model.simpleName(AnnotationFacts.typeOf(mirror)));
    final Map<? extends ExecutableElement, ? extends AnnotationValue> values =
        AnnotationFacts.valuesOf(mirror);
    if (values.isEmpty()) {
      return out.toString();
    }
    final List<String> parts = new ArrayList<>();
    for (final Map.Entry<? extends ExecutableElement, ? extends AnnotationValue> entry :
        values.entrySet()) {
      parts.add(part(entry.getKey(), entry.getValue(), values.size() == 1));
    }
    return out.append('(').append(String.join(", ", parts)).append(')').toString();
  }

  private static String part(
      final ExecutableElement member, final AnnotationValue held, final boolean only) {
    final String name = Model.simpleName(member);
    final String value = valueText(AnnotationFacts.valueOf(held));
    return only && VALUE_NAME.equals(name) ? value : name + "=" + value;
  }

  private static String valueText(final Object value) {
    if (value instanceof AnnotationMirror nested) {
      return text(nested);
    }
    if (value instanceof VariableElement constant) {
      return Model.qualifiedName((TypeElement) Model.enclosingOf(constant))
          + "."
          + Model.simpleName(constant);
    }
    if (value instanceof TypeMirror type) {
      return type + ".class";
    }
    if (value instanceof List<?> items) {
      final List<String> parts = new ArrayList<>();
      for (final Object item : items) {
        parts.add(valueText(AnnotationFacts.valueOf((AnnotationValue) item)));
      }
      return "{" + String.join(", ", parts) + "}";
    }
    return Literals.source(value);
  }
}
