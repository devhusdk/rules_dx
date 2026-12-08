package dx.docs.javadoc;

import com.google.common.collect.ImmutableList;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.Objects;
import javax.lang.model.element.Element;
import javax.lang.model.element.ElementKind;
import javax.lang.model.element.ExecutableElement;
import javax.lang.model.element.PackageElement;
import javax.lang.model.element.TypeElement;
import javax.lang.model.element.TypeParameterElement;
import javax.lang.model.element.VariableElement;
import javax.lang.model.type.ArrayType;
import javax.lang.model.type.DeclaredType;
import javax.lang.model.type.TypeKind;
import javax.lang.model.type.TypeMirror;
import javax.lang.model.type.WildcardType;
import javax.lang.model.util.Types;

/** Prints types for signatures and builds the symbol keys shared with {@code jvm_convert}. */
final class Names {
  /** The compiler's type utilities. */
  private final Types types;

  /** Creates a printer that erases types with {@code types}. */
  /* default */ Names(final Types types) {
    this.types = types;
  }

  /** Prints a type with simple names and its type arguments. */
  /* default */ String type(final TypeMirror mirror) {
    final TypeKind kind = Model.kindOf(mirror);
    if (kind.isPrimitive()) {
      return kind.name().toLowerCase(Locale.ROOT);
    }
    return switch (kind) {
      case DECLARED -> declared((DeclaredType) mirror);
      case ARRAY -> type(((ArrayType) mirror).getComponentType()) + "[]";
      case WILDCARD -> wildcard((WildcardType) mirror);
      case VOID -> "void";
      default -> mirror.toString();
    };
  }

  private String declared(final DeclaredType declared) {
    final StringBuilder out = new StringBuilder(Model.simpleName(declared.asElement()));
    final List<? extends TypeMirror> arguments = declared.getTypeArguments();
    if (!arguments.isEmpty()) {
      out.append('<');
      for (int index = 0; index < arguments.size(); index++) {
        if (index > 0) {
          out.append(", ");
        }
        out.append(type(arguments.get(index)));
      }
      out.append('>');
    }
    return out.toString();
  }

  private String wildcard(final WildcardType wildcard) {
    if (wildcard.getExtendsBound() != null) {
      return "? extends " + type(wildcard.getExtendsBound());
    }
    if (wildcard.getSuperBound() != null) {
      return "? super " + type(wildcard.getSuperBound());
    }
    return "?";
  }

  /** Prints the type parameters of a declaration, or an empty string. */
  /* default */ String typeParameters(final List<? extends TypeParameterElement> parameters) {
    if (parameters.isEmpty()) {
      return "";
    }
    final StringBuilder out = new StringBuilder("<");
    for (int index = 0; index < parameters.size(); index++) {
      final TypeParameterElement parameter = parameters.get(index);
      if (index > 0) {
        out.append(", ");
      }
      out.append(parameter.getSimpleName());
      final List<String> bounds = bounds(parameter);
      if (!bounds.isEmpty()) {
        out.append(" extends ").append(String.join(" & ", bounds));
      }
    }
    return out.append('>').toString();
  }

  private List<String> bounds(final TypeParameterElement parameter) {
    final List<String> bounds = new ArrayList<>();
    for (final TypeMirror bound : parameter.getBounds()) {
      final String printed = type(bound);
      if (!Objects.equals(printed, "Object")) {
        bounds.add(printed);
      }
    }
    return bounds;
  }

  /** The erased simple name of a type, with arrays written {@code T[]}. */
  /* default */ String erasedSimple(final TypeMirror mirror) {
    final TypeMirror erased = types.erasure(mirror);
    if (Model.isKind(erased, TypeKind.ARRAY)) {
      return erasedSimple(((ArrayType) erased).getComponentType()) + "[]";
    }
    if (Model.isKind(erased, TypeKind.DECLARED)) {
      return Model.simpleName(((DeclaredType) erased).asElement());
    }
    return type(erased);
  }

  /** The erased qualified name of a type, as used by {@code implements}. */
  /* default */ String erasedQualified(final TypeMirror mirror) {
    final TypeMirror erased = types.erasure(mirror);
    if (Model.isKind(erased, TypeKind.DECLARED)) {
      return Model.qualifiedName((TypeElement) ((DeclaredType) erased).asElement());
    }
    return erased.toString();
  }

  /** The overload list of a constructor or method. */
  /* default */ ImmutableList<String> overload(final ExecutableElement executable) {
    final ImmutableList.Builder<String> out = ImmutableList.builder();
    for (final VariableElement parameter : executable.getParameters()) {
      out.add(erasedSimple(parameter.asType()));
    }
    return out.build();
  }

  /** The qualified name of a symbol, without any overload list. */
  /* default */ static String qualified(final Element element) {
    if (element instanceof TypeElement type) {
      return type.getQualifiedName().toString();
    }
    if (element instanceof PackageElement pack) {
      return pack.getQualifiedName().toString();
    }
    final Element owner = Model.enclosingOf(element);
    final String name =
        Model.isKind(element, ElementKind.CONSTRUCTOR)
            ? Model.simpleName(owner)
            : Model.simpleName(element);
    return qualified(owner) + "." + name;
  }

  /** The reader-facing key of a symbol: {@code a.B.m(int,String)}. */
  /* default */ String key(final Element element) {
    if (element instanceof ExecutableElement executable) {
      return qualified(element) + "(" + String.join(",", overload(executable)) + ")";
    }
    return qualified(element);
  }
}
