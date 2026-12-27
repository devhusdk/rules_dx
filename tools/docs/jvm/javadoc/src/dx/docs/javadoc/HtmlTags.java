package dx.docs.javadoc;

import java.util.ArrayDeque;
import java.util.Deque;
import java.util.Locale;
import java.util.Objects;

/** Writes the Markdown for the HTML tags of a comment. */
final class HtmlTags {
  /** Where the Markdown goes. */
  private final MarkdownBuffer buffer;

  /** Whether each open list is ordered, innermost first. */
  private final Deque<Boolean> lists = new ArrayDeque<>();

  HtmlTags(final MarkdownBuffer buffer) {
    this.buffer = buffer;
  }

  void start(final String tag, final String source) {
    final String name = tag.toLowerCase(Locale.ROOT);
    switch (name) {
      case "pre" -> buffer.beginPre();
      case "ul", "ol" -> {
        lists.push(Objects.equals(name, "ol"));
        buffer.append(MarkdownBuffer.BREAK);
      }
      case "li" -> startItem();
      default -> buffer.append(startInline(name, source));
    }
  }

  void end(final String tag) {
    final String name = tag.toLowerCase(Locale.ROOT);
    switch (name) {
      case "pre" -> buffer.endPre();
      case "ul", "ol" -> endList();
      default -> buffer.append(endInline(name, tag));
    }
  }

  private void startItem() {
    buffer.trimBeforeItem();
    buffer.append(lists.isEmpty() || !lists.peek() ? "\n- " : "\n1. ");
  }

  private void endList() {
    if (!lists.isEmpty()) {
      lists.pop();
    }
    buffer.append(MarkdownBuffer.BREAK);
  }

  private String startInline(final String name, final String source) {
    return switch (name) {
      case "em", "i" -> "*";
      case "strong", "b" -> "**";
      case "p" -> buffer.choose(MarkdownBuffer.BREAK, "");
      case "br" -> buffer.choose("  \n", "\n");
      case "code" -> buffer.choose("`", "");
      default -> buffer.choose(Markdown.escape(source), "");
    };
  }

  private String endInline(final String name, final String raw) {
    return switch (name) {
      case "em", "i" -> "*";
      case "strong", "b" -> "**";
      case "p", "li", "br" -> "";
      case "code" -> buffer.choose("`", "");
      default -> buffer.choose(Markdown.escape("</" + raw + ">"), "");
    };
  }
}
