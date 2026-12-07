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
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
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
final class Docs {
  private final DocTrees trees;
  private final Names names;
  private final Elements elements;
  private final Types types;

  Docs(final DocTrees trees, final Names names, final Elements elements, final Types types) {
    this.trees = trees;
    this.names = names;
    this.elements = elements;
    this.types = types;
  }

  /** The parts of one resolved comment. */
  static final class Doc {
    String body = "";
    final Map<String, String> params = new LinkedHashMap<>();
    String returns;
    String deprecated;
    final List<String> throwsLines = new ArrayList<>();
    final List<String> seeLines = new ArrayList<>();
    String since;

    String markdown() {
      final StringBuilder out = new StringBuilder(body);
      if (deprecated != null) {
        out.append("\n\n**Deprecated.** ").append(deprecated);
      }
      if (!throwsLines.isEmpty()) {
        out.append("\n\n**Throws**\n");
        for (final String line : throwsLines) {
          out.append("\n- ").append(line);
        }
      }
      if (!seeLines.isEmpty()) {
        out.append("\n\n**See also**\n");
        for (final String line : seeLines) {
          out.append("\n- ").append(line);
        }
      }
      if (since != null) {
        out.append("\n\n**Since:** ").append(since);
      }
      return Markdown.tidy(out.toString());
    }
  }

  /** Resolves the documentation of one element, inheriting from overridden methods. */
  Doc of(final Element element) {
    final DocCommentTree comment = trees.getDocCommentTree(element);
    final TreePath path = trees.getPath(element);
    final Doc doc = new Doc();
    Doc inherited = null;
    if (element instanceof ExecutableElement executable) {
      final ExecutableElement overridden = overridden(executable);
      if (overridden != null) {
        inherited = of(overridden);
      }
    }
    if (comment != null && path != null) {
      final Renderer renderer =
          new Renderer(trees, names, new DocTreePath(path, comment), inherited);
      doc.body = renderer.render(comment.getFullBody());
      for (final DocTree tag : comment.getBlockTags()) {
        block(renderer, doc, tag);
      }
    }
    if (inherited != null) {
      if (doc.body.isEmpty()) {
        doc.body = inherited.body;
      }
      for (final Map.Entry<String, String> param : inherited.params.entrySet()) {
        doc.params.putIfAbsent(param.getKey(), param.getValue());
      }
      if (doc.returns == null) {
        doc.returns = inherited.returns;
      }
      if (comment == null) {
        doc.deprecated = inherited.deprecated;
        doc.throwsLines.addAll(inherited.throwsLines);
        doc.seeLines.addAll(inherited.seeLines);
        doc.since = inherited.since;
      }
    }
    return doc;
  }

  private static void block(final Renderer renderer, final Doc doc, final DocTree tag) {
    switch (tag.getKind()) {
      case PARAM -> {
        final ParamTree param = (ParamTree) tag;
        if (!param.isTypeParameter()) {
          doc.params.put(
              param.getName().getName().toString(), renderer.render(param.getDescription()));
        }
      }
      case RETURN -> doc.returns = renderer.render(((ReturnTree) tag).getDescription());
      case THROWS, EXCEPTION -> {
        final ThrowsTree thrown = (ThrowsTree) tag;
        final String description = renderer.render(thrown.getDescription());
        doc.throwsLines.add(
            "`"
                + thrown.getExceptionName().getSignature()
                + "`"
                + (description.isEmpty() ? "" : ": " + description));
      }
      case DEPRECATED -> doc.deprecated = renderer.render(((DeprecatedTree) tag).getBody());
      case SEE -> doc.seeLines.add(renderer.render(((SeeTree) tag).getReference()));
      case SINCE -> doc.since = renderer.render(((SinceTree) tag).getBody());
      default -> {}
    }
  }

  private ExecutableElement overridden(final ExecutableElement method) {
    if (!(method.getEnclosingElement() instanceof TypeElement owner)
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
      if (!seen.add(parent.getQualifiedName().toString())) {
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
