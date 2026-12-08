package dx.docs.javadoc;

import com.sun.source.util.DocTrees;
import java.util.HashSet;
import java.util.LinkedHashSet;
import java.util.Set;
import javax.lang.model.element.Element;
import javax.lang.model.element.ExecutableElement;
import javax.lang.model.element.PackageElement;
import javax.lang.model.element.TypeElement;
import javax.lang.model.element.VariableElement;
import javax.lang.model.util.ElementFilter;
import javax.lang.model.util.Elements;
import jdk.javadoc.doclet.DocletEnvironment;

/** Walks the documented packages and public types and hands each declaration to a sink. */
final class SymbolWalker {
  /** The documented sources. */
  private final DocletEnvironment environment;

  /** The compiler's element utilities. */
  private final Elements elements;

  /** The compiler's doc tree utilities. */
  private final DocTrees trees;

  /** The printer for types and symbol keys. */
  private final Names names;

  /** Prints declarations. */
  private final Signatures signatures;

  /** Receives each declaration. */
  private final SymbolSink sink;

  /** The declarations already visited. */
  private final Set<Element> seen = new HashSet<>();

  /** Creates a walker over {@code environment} that reports into {@code sink}. */
  /* default */ SymbolWalker(
      final DocletEnvironment environment, final Names names, final SymbolSink sink) {
    this.environment = environment;
    this.elements = EnvironmentFacts.elementsOf(environment);
    this.trees = EnvironmentFacts.treesOf(environment);
    this.names = names;
    this.signatures = new Signatures(names);
    this.sink = sink;
  }

  /** Visits every documented package and top-level type. */
  /* default */ void walk() {
    final Set<Element> roots = new LinkedHashSet<>();
    roots.addAll(environment.getSpecifiedElements());
    roots.addAll(environment.getIncludedElements());
    for (final PackageElement element : ElementFilter.packagesIn(roots)) {
      pack(element);
    }
    for (final TypeElement element : ElementFilter.typesIn(roots)) {
      if (Model.enclosingOf(element) instanceof PackageElement) {
        type(element);
      }
    }
  }

  private void pack(final PackageElement element) {
    if (element.isUnnamed() || trees.getPath(element) == null || !seen.add(element)) {
      return;
    }
    sink.emit(
        element,
        new SymbolHeader("package", Names.qualified(element), null, Names.qualified(element)),
        null);
  }

  private void type(final TypeElement element) {
    if (!seen.add(element) || !environment.isIncluded(element) || !Kinds.isPublic(element)) {
      return;
    }
    if (isExplicit(element)) {
      sink.emit(
          element,
          new SymbolHeader(
              Kinds.ofType(element), Names.qualified(element), null, signatures.type(element)),
          null);
    }
    for (final Element member : element.getEnclosedElements()) {
      if (environment.isIncluded(member) && Kinds.isPublic(member) && isExplicit(member)) {
        member(element, member);
      }
    }
  }

  private void member(final TypeElement owner, final Element member) {
    switch (Model.kindOf(member)) {
      case CLASS, INTERFACE, ENUM, ANNOTATION_TYPE -> type((TypeElement) member);
      case CONSTRUCTOR, METHOD -> executable(owner, (ExecutableElement) member);
      case FIELD, ENUM_CONSTANT -> field(owner, (VariableElement) member);
      default -> recordType(member);
    }
  }

  private void recordType(final Element member) {
    if (Model.isRecord(Model.kindOf(member))) {
      type((TypeElement) member);
    }
  }

  private void executable(final TypeElement owner, final ExecutableElement member) {
    sink.emit(
        member,
        new SymbolHeader(
            Kinds.ofExecutable(member),
            Names.qualified(member),
            names.overload(member),
            signatures.executable(member)),
        owner);
  }

  private void field(final TypeElement owner, final VariableElement member) {
    sink.emit(
        member,
        new SymbolHeader(
            Kinds.ofField(member), Names.qualified(member), null, signatures.field(member)),
        owner);
  }

  private boolean isExplicit(final Element element) {
    return EnvironmentFacts.isExplicit(elements, element);
  }
}
