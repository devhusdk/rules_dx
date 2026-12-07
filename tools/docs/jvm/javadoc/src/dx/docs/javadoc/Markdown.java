package dx.docs.javadoc;

final class Markdown {
  private Markdown() {}

  /** Collapses blank runs and trims trailing spaces. */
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
      final char ch = text.charAt(index);
      if (ch == '\\' || ch == '`' || ch == '*' || ch == '_' || ch == '[' || ch == ']') {
        out.append('\\').append(ch);
      } else if (ch == '<') {
        out.append("&lt;");
      } else if (ch == '>') {
        out.append("&gt;");
      } else {
        out.append(ch);
      }
    }
    return out.toString();
  }

  static String code(final String text) {
    final String flat = text.replaceAll("\\s*\n\\s*", " ").trim();
    int longest = 0;
    int run = 0;
    for (int index = 0; index < flat.length(); index++) {
      run = flat.charAt(index) == '`' ? run + 1 : 0;
      longest = Math.max(longest, run);
    }
    final String fence = "`".repeat(longest + 1);
    final String pad = flat.startsWith("`") || flat.endsWith("`") ? " " : "";
    return fence + pad + flat + pad + fence;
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
