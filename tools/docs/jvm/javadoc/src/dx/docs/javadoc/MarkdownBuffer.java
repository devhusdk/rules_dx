package dx.docs.javadoc;

/** The Markdown written so far, with a separate buffer for the preformatted block being read. */
final class MarkdownBuffer {
  /** A blank line between Markdown blocks. */
  /* default */ static final String BREAK = "\n\n";

  /** The Markdown written so far. */
  private String out = "";

  /** The text of the preformatted block being read. */
  private String preText = "";

  /** Whether the buffer is inside a preformatted block. */
  private boolean preformatted;

  /** Replaces the written Markdown and returns what was there. */
  /* default */ String swap(final String replacement) {
    final String previous = out;
    out = replacement;
    return previous;
  }

  /** Appends Markdown, to the preformatted block when one is open. */
  /* default */ void append(final String text) {
    if (preformatted) {
      preText += text;
    } else {
      out += text;
    }
  }

  /** Picks the text for outside a preformatted block or for inside one. */
  /* default */ String choose(final String outside, final String inside) {
    return preformatted ? inside : outside;
  }

  /** Appends text of the comment, which is escaped unless it is preformatted. */
  /* default */ void appendText(final String body) {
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

  /** Appends an HTML entity. */
  /* default */ void appendEntity(final String name) {
    final String entity = Markdown.entity(name);
    append(choose(Markdown.escape(entity), entity));
  }

  /** Appends literal text as code. */
  /* default */ void appendCode(final String body) {
    append(choose(Markdown.code(body), body));
  }

  /** Starts collecting a preformatted block. */
  /* default */ void beginPre() {
    preformatted = true;
    preText = "";
  }

  /** Writes the collected preformatted block as a fenced code block. */
  /* default */ void endPre() {
    if (!preformatted) {
      return;
    }
    out += Preformatted.fenced(preText);
    preformatted = false;
  }

  /** Drops trailing space so a list item starts on its own line. */
  /* default */ void trimBeforeItem() {
    if (!preformatted && !out.endsWith(BREAK)) {
      out = out.replaceAll("\\s+$", "");
    }
  }
}
