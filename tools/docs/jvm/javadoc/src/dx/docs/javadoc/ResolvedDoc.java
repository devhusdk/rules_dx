package dx.docs.javadoc;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/** The parts of one resolved comment. */
final class ResolvedDoc {
  /** The main text of the comment. */
  private String text = "";

  /** The text of each documented parameter, by parameter name. */
  private final Map<String, String> paramTexts = new ConcurrentHashMap<>();

  /** The text of the return tag, or null when the comment has none. */
  private String returned;

  /** The text of the deprecation tag, or null when the comment has none. */
  private String deprecation;

  /** One line for each throws tag. */
  private final List<String> thrownLines = new ArrayList<>();

  /** One line for each see tag. */
  private final List<String> seeAlsoLines = new ArrayList<>();

  /** The text of the since tag, or null when the comment has none. */
  private String release;

  /** The main text of the comment. */
  /* default */ String body() {
    return text;
  }

  /** The text of the named parameter, or an empty string when it is not documented. */
  /* default */ String paramText(final String name) {
    return paramTexts.getOrDefault(name, "");
  }

  /** The text of the return tag, or an empty string when the comment has none. */
  /* default */ String returnsText() {
    return returned == null ? "" : returned;
  }

  /** Replaces the main text. */
  /* default */ void setBody(final String body) {
    text = body;
  }

  /** Documents one parameter. */
  /* default */ void putParam(final String name, final String description) {
    paramTexts.put(name, description);
  }

  /** Sets the text of the return tag. */
  /* default */ void setReturns(final String description) {
    returned = description;
  }

  /** Sets the text of the deprecation tag. */
  /* default */ void setDeprecated(final String description) {
    deprecation = description;
  }

  /** Adds one throws tag. */
  /* default */ void addThrows(final String line) {
    thrownLines.add(line);
  }

  /** Adds one see tag. */
  /* default */ void addSee(final String line) {
    seeAlsoLines.add(line);
  }

  /** Sets the text of the since tag. */
  /* default */ void setSince(final String text) {
    release = text;
  }

  /**
   * Fills what this comment leaves out from the comment it overrides.
   *
   * @param parent the comment of the overridden method
   * @param uncommented whether this element has no comment at all, so the tags come along too
   */
  /* default */ void inheritFrom(final ResolvedDoc parent, final boolean uncommented) {
    if (text.isEmpty()) {
      text = parent.body();
    }
    parent.copyParamsInto(paramTexts);
    if (returned == null) {
      returned = parent.returned;
    }
    if (uncommented) {
      deprecation = parent.deprecation;
      thrownLines.addAll(parent.thrownLines);
      seeAlsoLines.addAll(parent.seeAlsoLines);
      release = parent.release;
    }
  }

  private void copyParamsInto(final Map<String, String> target) {
    paramTexts.forEach(target::putIfAbsent);
  }

  /** The comment as the Markdown the shared site renders. */
  /* default */ String markdown() {
    final StringBuilder out = new StringBuilder(text);
    if (deprecation != null) {
      out.append("\n\n**Deprecated.** ").append(deprecation);
    }
    appendList(out, "Throws", thrownLines);
    appendList(out, "See also", seeAlsoLines);
    if (release != null) {
      out.append("\n\n**Since:** ").append(release);
    }
    return Markdown.tidy(out.toString());
  }

  private static void appendList(
      final StringBuilder out, final String heading, final List<String> lines) {
    if (lines.isEmpty()) {
      return;
    }
    out.append("\n\n**").append(heading).append("**\n");
    for (final String line : lines) {
      out.append("\n- ").append(line);
    }
  }
}
