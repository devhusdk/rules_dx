package dx.docs.javadoc;

/** Small Markdown text helpers shared by the renderers. */
final class Markdown {
  private Markdown() {}

  static String tidy(final String text) {
    final StringBuilder out = new StringBuilder();
    int blank = 0;
    for (final String line : text.split("\n", -1)) {
      final String trimmed = line.replaceAll("[ \t]+$", "");
      if (trimmed.isEmpty()) {
        blank++;
        continue;
      }
      if (out.length() > 0) {
        out.append(blank > 0 ? "\n\n" : "\n");
      }
      blank = 0;
      out.append(trimmed);
    }
    return out.toString();
  }

  static String escape(final String text) {
    final StringBuilder out = new StringBuilder();
    for (int index = 0; index < text.length(); index++) {
      out.append(escaped(text.charAt(index)));
    }
    return out.toString();
  }

  private static String escaped(final char letter) {
    return switch (letter) {
      case '\\', '`', '*', '_', '[', ']' -> "\\" + letter;
      case '<' -> "&lt;";
      case '>' -> "&gt;";
      default -> String.valueOf(letter);
    };
  }

  static String code(final String text) {
    final String flat = text.replaceAll("\\s*\n\\s*", " ").trim();
    final String fence = "`".repeat(longestBacktickRun(flat) + 1);
    final String pad = flat.startsWith("`") || flat.endsWith("`") ? " " : "";
    return fence + pad + flat + pad + fence;
  }

  static int longestBacktickRun(final String text) {
    int longest = 0;
    int run = 0;
    for (int index = 0; index < text.length(); index++) {
      run = text.charAt(index) == '`' ? run + 1 : 0;
      longest = Math.max(longest, run);
    }
    return longest;
  }

  static String entity(final String name) {
    return switch (name) {
      case "lt" -> "<";
      case "gt" -> ">";
      case "amp" -> "&";
      case "quot" -> "\"";
      case "apos" -> "'";
      case "nbsp" -> " ";
      default -> "&" + name + ";";
    };
  }
}
