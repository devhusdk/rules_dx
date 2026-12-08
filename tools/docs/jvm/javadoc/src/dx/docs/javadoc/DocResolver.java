package dx.docs.javadoc;

import com.sun.source.doctree.DeprecatedTree;
import com.sun.source.doctree.DocCommentTree;
import com.sun.source.doctree.DocTree;
import com.sun.source.doctree.ParamTree;
import com.sun.source.doctree.ReturnTree;
import com.sun.source.doctree.SeeTree;
import com.sun.source.doctree.SinceTree;
import com.sun.source.doctree.ThrowsTree;
import com.sun.source.util.DocTreePath;
import com.sun.source.util.DocTrees;
import com.sun.source.util.TreePath;
import java.util.Set;
import java.util.TreeSet;
import javax.lang.model.element.Element;
import javax.lang.model.element.ExecutableElement;
import javax.lang.model.element.Modifier;
import javax.lang.model.element.TypeElement;
import javax.lang.model.type.DeclaredType;
import javax.lang.model.type.TypeMirror;
import javax.lang.model.util.ElementFilter;
import javax.lang.model.util.Elements;
import javax.lang.model.util.Types;

/** Converts Javadoc comments to the Markdown the shared site renders. */
final class DocResolver {
  /** The compiler's doc tree utilities. */
  private final DocTrees trees;

  /** The printer for types and symbol keys. */
  private final Names names;

  /** The compiler's element utilities. */
  private final Elements elements;

  /** The compiler's type utilities. */
  private final Types types;

  /** Creates a resolver over the utilities of one compilation. */
  /* default */ DocResolver(
      final DocTrees trees, final Names names, final Elements elements, final Types types) {
    this.trees = trees;
    this.names = names;
    this.elements = elements;
    this.types = types;
  }

  /** Resolves the documentation of one element, inheriting from overridden methods. */
  /* default */ ResolvedDoc resolve(final Element element) {
    final DocCommentTree comment = trees.getDocCommentTree(element);
    final TreePath path = trees.getPath(element);
    final ResolvedDoc doc = new ResolvedDoc();
    final ResolvedDoc inherited = inheritedFor(element);
    if (comment != null && path != null) {
      final Renderer renderer =
          new Renderer(trees, names, new DocTreePath(path, comment), inherited);
      doc.setBody(renderer.render(comment.getFullBody()));
      for (final DocTree tag : comment.getBlockTags()) {
        readTag(renderer, doc, tag);
      }
    }
    if (inherited != null) {
      doc.inheritFrom(inherited, comment == null);
    }
    return doc;
  }

  private ResolvedDoc inheritedFor(final Element element) {
    if (element instanceof ExecutableElement executable) {
      final ExecutableElement overridden = overridden(executable);
      if (overridden != null) {
        return resolve(overridden);
      }
    }
    return null;
  }

  private static void readTag(final Renderer renderer, final ResolvedDoc doc, final DocTree tag) {
    switch (DocFacts.kindOf(tag)) {
      case PARAM -> readParam(renderer, doc, (ParamTree) tag);
      case RETURN -> doc.setReturns(renderer.render(((ReturnTree) tag).getDescription()));
      case THROWS, EXCEPTION -> readThrows(renderer, doc, (ThrowsTree) tag);
      case DEPRECATED -> doc.setDeprecated(renderer.render(((DeprecatedTree) tag).getBody()));
      case SEE -> doc.addSee(renderer.render(((SeeTree) tag).getReference()));
      case SINCE -> doc.setSince(renderer.render(((SinceTree) tag).getBody()));
      default -> {
        // Other tags do not reach the record.
      }
    }
  }

  private static void readParam(
      final Renderer renderer, final ResolvedDoc doc, final ParamTree param) {
    if (!param.isTypeParameter()) {
      doc.putParam(DocFacts.nameOf(param), renderer.render(param.getDescription()));
    }
  }

  private static void readThrows(
      final Renderer renderer, final ResolvedDoc doc, final ThrowsTree thrown) {
    final String description = renderer.render(thrown.getDescription());
    doc.addThrows(
        "`"
            + thrown.getExceptionName().getSignature()
            + "`"
            + (description.isEmpty() ? "" : ": " + description));
  }

  private ExecutableElement overridden(final ExecutableElement method) {
    if (!(Model.enclosingOf(method) instanceof TypeElement owner)
        || method.getModifiers().contains(Modifier.STATIC)) {
      return null;
    }
    return search(method, owner, owner, new TreeSet<>());
  }

  private ExecutableElement search(
      final ExecutableElement method,
      final TypeElement owner,
      final TypeElement from,
      final Set<String> seen) {
    for (final TypeMirror supertype : types.directSupertypes(from.asType())) {
      if (!(supertype instanceof DeclaredType declared)) {
        continue;
      }
      final TypeElement parent = (TypeElement) declared.asElement();
      if (!seen.add(Model.qualifiedName(parent))) {
        continue;
      }
      for (final ExecutableElement candidate :
          ElementFilter.methodsIn(parent.getEnclosedElements())) {
        if (elements.overrides(method, candidate, owner)) {
          return candidate;
        }
      }
      final ExecutableElement deeper = search(method, owner, parent, seen);
      if (deeper != null) {
        return deeper;
      }
    }
    return null;
  }
}
