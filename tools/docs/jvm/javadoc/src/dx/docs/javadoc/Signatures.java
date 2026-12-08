package dx.docs.javadoc;

import java.util.ArrayList;
import java.util.List;
import javax.lang.model.element.ElementKind;
import javax.lang.model.element.ExecutableElement;
import javax.lang.model.element.TypeElement;
import javax.lang.model.element.VariableElement;
import javax.lang.model.type.TypeKind;
import javax.lang.model.type.TypeMirror;

/** Prints the declaration of a type, method, constructor or field the way the docs show it. */
final class Signatures {
  /** The simple name of the class every class extends. */
  private static final String OBJECT = "Object";

  /** The separator between the items of a clause. */
  private static final String COMMA = ", ";

  /** The prefix of the clause that lists thrown types. */
  private static final String THROWS = " throws ";

  /** The prefix of the clause that lists extended types. */
  private static final String EXTENDS = " extends ";

  /** The printer for types. */
  private final Names names;

  /** Creates a printer that writes types with {@code names}. */
  /* default */ Signatures(final Names names) {
    this.names = names;
  }

  /** The declaration of a type. */
  /* default */ String type(final TypeElement element) {
    final ElementKind kind = Model.kindOf(element);
    final StringBuilder out = new StringBuilder(AnnotationText.documented(element));
    out.append(Modifiers.render(element, Modifiers.allowedForType(kind), /* inInterface= */ false));
    out.append(Kinds.keyword(kind)).append(' ').append(Model.simpleName(element));
    out.append(names.typeParameters(element.getTypeParameters()));
    if (kind == ElementKind.CLASS) {
      out.append(superclassClause(element));
    }
    if (kind != ElementKind.ANNOTATION_TYPE) {
      out.append(interfacesClause(element, Kinds.isInterface(kind)));
    }
    return out.append(permittedClause(element)).toString();
  }

  private String superclassClause(final TypeElement element) {
    if (!Model.isKind(element.getSuperclass(), TypeKind.DECLARED)) {
      return "";
    }
    final String printed = names.type(element.getSuperclass());
    return printed.equals(OBJECT) ? "" : EXTENDS + printed;
  }

  private String interfacesClause(final TypeElement element, final boolean face) {
    final List<String> faces = printAll(element.getInterfaces());
    if (faces.isEmpty()) {
      return "";
    }
    return (face ? EXTENDS : " implements ") + String.join(COMMA, faces);
  }

  private String permittedClause(final TypeElement element) {
    final List<String> permitted = printAll(element.getPermittedSubclasses());
    return permitted.isEmpty() ? "" : " permits " + String.join(COMMA, permitted);
  }

  private List<String> printAll(final List<? extends TypeMirror> mirrors) {
    final List<String> printed = new ArrayList<>();
    for (final TypeMirror mirror : mirrors) {
      printed.add(names.type(mirror));
    }
    return printed;
  }

  /** The declaration of a method or constructor. */
  /* default */ String executable(final ExecutableElement element) {
    final boolean inInterface = Kinds.isInterface(Model.enclosingKindOf(element));
    final StringBuilder out = new StringBuilder(AnnotationText.documented(element));
    out.append(Modifiers.render(element, Modifiers.MEMBER, inInterface));
    final String generics = names.typeParameters(element.getTypeParameters());
    if (!generics.isEmpty()) {
      out.append(generics).append(' ');
    }
    if (Model.isKind(element, ElementKind.METHOD)) {
      out.append(names.type(element.getReturnType())).append(' ');
      out.append(Model.simpleName(element));
    } else {
      out.append(Model.simpleName(Model.enclosingOf(element)));
    }
    out.append('(').append(parameterList(element)).append(')');
    final List<String> thrown = printAll(element.getThrownTypes());
    if (!thrown.isEmpty()) {
      out.append(THROWS).append(String.join(COMMA, thrown));
    }
    return out.toString();
  }

  private String parameterList(final ExecutableElement element) {
    final List<String> items = new ArrayList<>();
    final List<? extends VariableElement> parameters = element.getParameters();
    for (int index = 0; index < parameters.size(); index++) {
      final VariableElement parameter = parameters.get(index);
      final boolean last = index == parameters.size() - 1;
      final String printed = names.type(parameter.asType());
      final String shown =
          last && element.isVarArgs() && printed.endsWith("[]")
              ? printed.substring(0, printed.length() - 2) + "..."
              : printed;
      items.add(shown + ' ' + Model.simpleName(parameter));
    }
    return String.join(COMMA, items);
  }

  /** The declaration of a field or enum constant. */
  /* default */ String field(final VariableElement element) {
    if (Model.isKind(element, ElementKind.ENUM_CONSTANT)) {
      return AnnotationText.documented(element) + Model.simpleName(element);
    }
    final boolean inInterface = Kinds.isInterface(Model.enclosingKindOf(element));
    final StringBuilder out = new StringBuilder(AnnotationText.documented(element));
    out.append(Modifiers.render(element, Modifiers.FIELD, inInterface));
    out.append(names.type(element.asType())).append(' ').append(Model.simpleName(element));
    if (Kinds.isConstant(element)) {
      out.append(" = ").append(Literals.source(element.getConstantValue()));
    }
    return out.toString();
  }
}
