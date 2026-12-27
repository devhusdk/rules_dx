package dx.docs.javadoc;

import dx.docs.jvm.ApiRecordWriter;
import java.util.ArrayList;
import java.util.List;
import javax.lang.model.element.Element;
import javax.lang.model.element.ElementKind;
import javax.lang.model.element.ExecutableElement;
import javax.lang.model.element.PackageElement;
import javax.lang.model.element.TypeElement;
import javax.lang.model.element.VariableElement;
import javax.lang.model.type.TypeKind;
import javax.lang.model.type.TypeMirror;

/** Collects what the record says about one declaration besides its signature. */
final class SymbolDetails {
  /** The printer for types and symbol keys. */
  private final Names names;

  SymbolDetails(final Names names) {
    this.names = names;
  }

  ApiRecordWriter.Symbol symbol(
      final Element element,
      final SymbolHeader header,
      final TypeElement owner,
      final ResolvedDoc doc,
      final SourceSpot spot) {
    final List<ApiRecordWriter.Param> params = new ArrayList<>();
    List<String> overload = null;
    ApiRecordWriter.Returns returns = null;
    if (element instanceof ExecutableElement executable) {
      overload = names.overload(executable);
      params.addAll(parameters(executable, doc));
      returns = returnsOf(executable, doc);
    }
    return ApiRecordWriter.Symbol.builder(
            header.qualified(),
            header.kind(),
            header.signature(),
            doc.markdown(),
            spot.file(),
            spot.line())
        .withOverload(overload)
        .withParams(params)
        .withReturns(returns)
        .withMemberOf(memberOf(element, owner))
        .withImplements(implementsOf(element))
        .build();
  }

  private List<ApiRecordWriter.Param> parameters(
      final ExecutableElement executable, final ResolvedDoc doc) {
    final List<ApiRecordWriter.Param> params = new ArrayList<>();
    for (final VariableElement parameter : executable.getParameters()) {
      final String name = Model.simpleName(parameter);
      params.add(
          new ApiRecordWriter.Param(name, names.type(parameter.asType()), doc.paramText(name)));
    }
    return params;
  }

  private ApiRecordWriter.Returns returnsOf(
      final ExecutableElement executable, final ResolvedDoc doc) {
    if (Model.isKind(executable.getReturnType(), TypeKind.VOID)
        || !Model.isKind(executable, ElementKind.METHOD)) {
      return null;
    }
    return new ApiRecordWriter.Returns(names.type(executable.getReturnType()), doc.returnsText());
  }

  private static String memberOf(final Element element, final TypeElement owner) {
    if (owner != null) {
      return Names.qualified(owner);
    }
    if (!(element instanceof TypeElement)) {
      return null;
    }
    final Element parent = Model.enclosingOf(element);
    if (parent instanceof PackageElement pack && !pack.isUnnamed()) {
      return Names.qualified(pack);
    }
    return parent instanceof TypeElement ? Names.qualified(parent) : null;
  }

  private List<String> implementsOf(final Element element) {
    final List<String> supers = new ArrayList<>();
    if (element instanceof TypeElement type) {
      addSuperclass(supers, type);
      for (final TypeMirror face : type.getInterfaces()) {
        supers.add(names.erasedQualified(face));
      }
    }
    return supers;
  }

  private void addSuperclass(final List<String> supers, final TypeElement type) {
    if (!Model.isKind(type.getSuperclass(), TypeKind.DECLARED)) {
      return;
    }
    final String name = names.erasedQualified(type.getSuperclass());
    if (!isImplicitSuper(name)) {
      supers.add(name);
    }
  }

  /** Whether a class has the supertype without writing it. */
  private static boolean isImplicitSuper(final String name) {
    return switch (name) {
      case "java.lang.Object", "java.lang.Enum", "java.lang.Record" -> true;
      default -> false;
    };
  }
}
