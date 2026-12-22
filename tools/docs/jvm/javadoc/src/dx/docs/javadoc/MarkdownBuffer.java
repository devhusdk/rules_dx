package dx.docs.javadoc;

/** The Markdown written so far, with a separate buffer for the preformatted block being read. */
final class MarkdownBuffer {
  /** A blank line between Markdown blocks. */
  static final String BREAK = "\n\n";

  /** The Markdown written so far. */
  private String out = "";

  /** The text of the preformatted block being read. */
  private String preText = "";

  /** Whether the buffer is inside a preformatted block. */
  private boolean preformatted;

  String swap(final String replacement) {
    final String previous = out;
    out = replacement;
    return previous;
  }

  void append(final String text) {
    if (preformatted) {
      preText += text;
    } else {
      out += text;
    }
  }

  String choose(final String outside, final String inside) {
    return preformatted ? inside : outside;
  }

  void appendText(final String body) {
    if (preformatted) {
      preText += body;
      return;
    }
    String text = body.replaceAll("\n[ \t]+", "\n");
    if (out.isEmpty() || Character.isWhitespace(out.charAt(out.length() - 1))) {
      text = text.replaceAll("^\\s+", "");
    }
    out += Markdown.escape(text);
  }

  void appendEntity(final String name) {
    final String entity = Markdown.entity(name);
    append(choose(Markdown.escape(entity), entity));
  }

  void appendCode(final String body) {
    append(choose(Markdown.code(body), body));
  }

  void beginPre() {
    preformatted = true;
    preText = "";
  }

  void endPre() {
    if (!preformatted) {
      return;
    }
    out += Preformatted.fenced(preText);
    preformatted = false;
  }

  void trimBeforeItem() {
    if (!preformatted && !out.endsWith(BREAK)) {
      out = out.replaceAll("\\s+$", "");
    }
  }
}
