package dx.docs.javadoc;

import com.sun.source.doctree.DocTree;
import com.sun.source.doctree.EndElementTree;
import com.sun.source.doctree.EntityTree;
import com.sun.source.doctree.LinkTree;
import com.sun.source.doctree.LiteralTree;
import com.sun.source.doctree.ReferenceTree;
import com.sun.source.doctree.StartElementTree;
import com.sun.source.doctree.TextTree;
import com.sun.source.util.DocTreePath;
import com.sun.source.util.DocTrees;
import java.util.List;
import java.util.Objects;
import javax.lang.model.element.Element;

/** Renders inline doc trees of one comment as Markdown. */
final class Renderer {
  /** The compiler's doc tree utilities. */
  private final DocTrees trees;

  /** The printer for symbol keys. */
  private final Names names;

  /** The comment being rendered. */
  private final DocTreePath root;

  /** The comment of the overridden method, or null. */
  private final ResolvedDoc inherited;

  /** The Markdown rendered so far. */
  private final MarkdownBuffer buffer = new MarkdownBuffer();

  /** Writes the HTML tags of the comment. */
  private final HtmlTags tags = new HtmlTags(buffer);

  /** Creates a renderer for the comment at {@code root}. */
  /* default */ Renderer(
      final DocTrees trees,
      final Names names,
      final DocTreePath root,
      final ResolvedDoc inherited) {
    this.trees = trees;
    this.names = names;
    this.root = root;
    this.inherited = inherited;
  }

  /** Renders a list of inline nodes as tidy Markdown. */
  /* default */ String render(final List<? extends DocTree> nodes) {
    final String saved = buffer.swap("");
    for (final DocTree node : nodes) {
      node(node);
    }
    return Markdown.tidy(buffer.swap(saved));
  }

  private void node(final DocTree node) {
    switch (DocFacts.kindOf(node)) {
      case TEXT -> buffer.appendText(((TextTree) node).getBody());
      case ENTITY -> buffer.appendEntity(DocFacts.nameOf((EntityTree) node));
      case CODE, LITERAL -> buffer.appendCode(((LiteralTree) node).getBody().getBody());
      case LINK, LINK_PLAIN -> link((LinkTree) node);
      case REFERENCE -> buffer.append(reference((ReferenceTree) node, null, node));
      case INHERIT_DOC -> buffer.append(inheritedBody());
      default -> tag(node);
    }
  }

  private String inheritedBody() {
    return inherited == null ? "" : inherited.body();
  }

  private void tag(final DocTree node) {
    switch (DocFacts.kindOf(node)) {
      case START_ELEMENT -> tags.start(DocFacts.nameOf((StartElementTree) node), node.toString());
      case END_ELEMENT -> tags.end(DocFacts.nameOf((EndElementTree) node));
      case COMMENT -> {
        // Comments do not render.
      }
      default -> buffer.append(Markdown.escape(node.toString()));
    }
  }

  private void link(final LinkTree tree) {
    final List<? extends DocTree> label = tree.getLabel();
    final String shown = label.isEmpty() ? null : render(label);
    buffer.append(reference(tree.getReference(), shown, tree));
  }

  private String reference(
      final ReferenceTree reference, final String shown, final DocTree parent) {
    final String signature = reference.getSignature();
    final Element target =
        trees.getElement(new DocTreePath(new DocTreePath(root, parent), reference));
    final String label = shown == null ? defaultLabel(signature) : shown;
    return "[" + label.replace("\n", " ") + "](jvm:" + keyOf(target, signature) + ")";
  }

  private static String defaultLabel(final String signature) {
    final int hash = signature.indexOf('#');
    final String owner = hash < 0 ? signature : signature.substring(0, hash);
    final String member = hash < 0 ? "" : signature.substring(hash + 1);
    final String simple = owner.substring(owner.lastIndexOf('.') + 1);
    final String label = simple + (simple.isEmpty() || member.isEmpty() ? "" : ".") + member;
    return label.replace("[", "").replace("]", "");
  }

  private String keyOf(final Element target, final String signature) {
    if (target != null
        && target.asType() != null
        && !Objects.equals(Model.kindOf(target).name(), "TYPE_PARAMETER")) {
      return names.key(target);
    }
    final String key = signature.replace('#', '.');
    return key.startsWith(".") ? key.substring(1) : key;
  }
}
