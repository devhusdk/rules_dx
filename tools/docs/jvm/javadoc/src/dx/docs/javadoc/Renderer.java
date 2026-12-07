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
import java.util.ArrayDeque;
import java.util.Deque;
import java.util.List;
import java.util.Locale;
import java.util.Objects;
import javax.lang.model.element.Element;

/** Renders inline doc trees of one comment as Markdown. */
final class Renderer {
  private final DocTrees trees;
  private final Names names;
  private final DocTreePath root;
  private final Docs.Doc inherited;
  private String out = "";
  private String pre;
  private final Deque<Boolean> lists = new ArrayDeque<>();

  Renderer(
      final DocTrees trees, final Names names, final DocTreePath root, final Docs.Doc inherited) {
    this.trees = trees;
    this.names = names;
    this.root = root;
    this.inherited = inherited;
  }

  String render(final List<? extends DocTree> nodes) {
    final String saved = out;
    out = "";
    for (final DocTree node : nodes) {
      node(node);
    }
    final String result = Markdown.tidy(out);
    out = saved;
    return result;
  }

  private void append(final String text) {
    if (pre != null) {
      pre += text;
    } else {
      out += text;
    }
  }

  private void node(final DocTree node) {
    switch (node.getKind()) {
      case TEXT -> text(((TextTree) node).getBody());
      case ENTITY -> {
        final String entity = Markdown.entity(((EntityTree) node).getName().toString());
        append(pre != null ? entity : Markdown.escape(entity));
      }
      case START_ELEMENT -> start((StartElementTree) node);
      case END_ELEMENT -> end(((EndElementTree) node).getName().toString());
      case CODE, LITERAL -> {
        final String body = ((LiteralTree) node).getBody().getBody();
        append(pre != null ? body : Markdown.code(body));
      }
      case LINK, LINK_PLAIN -> link((LinkTree) node);
      case REFERENCE -> append(reference((ReferenceTree) node, null, node));
      case INHERIT_DOC -> append(inherited == null ? "" : inherited.body);
      case COMMENT -> {}
      default -> append(Markdown.escape(node.toString()));
    }
  }

  private void text(final String body) {
    if (pre != null) {
      pre += body;
      return;
    }
    String text = body.replaceAll("\n[ \t]+", "\n");
    if (out.isEmpty() || Character.isWhitespace(out.charAt(out.length() - 1))) {
      text = text.replaceAll("^\\s+", "");
    }
    out += Markdown.escape(text);
  }

  private void start(final StartElementTree tree) {
    final String name = tree.getName().toString().toLowerCase(Locale.ROOT);
    switch (name) {
      case "p" -> append(pre != null ? "" : "\n\n");
      case "br" -> append(pre != null ? "\n" : "  \n");
      case "code" -> append(pre != null ? "" : "`");
      case "pre" -> pre = "";
      case "ul", "ol" -> {
        lists.push(Objects.equals(name, "ol"));
        append("\n\n");
      }
      case "li" -> {
        if (pre == null && !out.endsWith("\n\n")) {
          out = out.replaceAll("\\s+$", "");
        }
        append(lists.isEmpty() || !lists.peek() ? "\n- " : "\n1. ");
      }
      case "em", "i" -> append("*");
      case "strong", "b" -> append("**");
      default -> append(pre != null ? "" : Markdown.escape(tree.toString()));
    }
  }

  private void end(final String raw) {
    final String name = raw.toLowerCase(Locale.ROOT);
    switch (name) {
      case "p", "li", "br" -> {}
      case "code" -> append(pre != null ? "" : "`");
      case "pre" -> {
        if (pre != null) {
          final String block = dedent(pre);
          int longest = 0;
          int run = 0;
          for (int index = 0; index < block.length(); index++) {
            run = block.charAt(index) == '`' ? run + 1 : 0;
            longest = Math.max(longest, run);
          }
          final String fence = "`".repeat(Math.max(3, longest + 1));
          out += "\n\n" + fence + "\n" + block + "\n" + fence + "\n\n";
          pre = null;
        }
      }
      case "ul", "ol" -> {
        if (!lists.isEmpty()) {
          lists.pop();
        }
        append("\n\n");
      }
      case "em", "i" -> append("*");
      case "strong", "b" -> append("**");
      default -> append(pre != null ? "" : Markdown.escape("</" + raw + ">"));
    }
  }

  private static String dedent(final String block) {
    final String[] lines = block.replaceAll("^\\n+|\\s+$", "").split("\n", -1);
    int indent = Integer.MAX_VALUE;
    for (final String line : lines) {
      if (!line.trim().isEmpty()) {
        int spaces = 0;
        while (spaces < line.length() && line.charAt(spaces) == ' ') {
          spaces++;
        }
        indent = Math.min(indent, spaces);
      }
    }
    final StringBuilder result = new StringBuilder();
    for (int index = 0; index < lines.length; index++) {
      if (index > 0) {
        result.append('\n');
      }
      final String line = lines[index];
      result.append(
          line.length() >= indent && indent != Integer.MAX_VALUE
              ? line.substring(indent)
              : line.trim());
    }
    return result.toString();
  }

  private void link(final LinkTree tree) {
    final List<? extends DocTree> label = tree.getLabel();
    final String shown = label.isEmpty() ? null : render(label);
    append(reference(tree.getReference(), shown, tree));
  }

  private String reference(
      final ReferenceTree reference, final String shown, final DocTree parent) {
    final String signature = reference.getSignature();
    final int hash = signature.indexOf('#');
    final String owner = hash < 0 ? signature : signature.substring(0, hash);
    final String member = hash < 0 ? "" : signature.substring(hash + 1);
    String label = shown;
    if (label == null) {
      final String simple = owner.substring(owner.lastIndexOf('.') + 1);
      label = simple + (simple.isEmpty() || member.isEmpty() ? "" : ".") + member;
      label = label.replace("[", "").replace("]", "");
    }
    final Element target =
        trees.getElement(new DocTreePath(new DocTreePath(root, parent), reference));
    String key;
    if (target == null
        || target.asType() == null
        || Objects.equals(target.getKind().name(), "TYPE_PARAMETER")) {
      key = signature.replace('#', '.');
      if (key.startsWith(".")) {
        key = key.substring(1);
      }
    } else {
      key = names.key(target);
    }
    return "[" + label.replace("\n", " ") + "](jvm:" + key + ")";
  }
}
