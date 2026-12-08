package dx.docs.javadoc;

/** Turns the text of a preformatted block into a fenced Markdown code block. */
final class Preformatted {
  private Preformatted() {}

  /** The block as a fenced code block, set off by blank lines. */
  /* default */ static String fenced(final String raw) {
    final String block = dedent(raw);
    final String fence = "`".repeat(Math.max(3, Markdown.longestBacktickRun(block) + 1));
    return "\n\n" + fence + "\n" + block + "\n" + fence + "\n\n";
  }

  private static String dedent(final String block) {
    final String[] lines = block.replaceAll("^\\n+|\\s+$", "").split("\n", -1);
    int indent = Integer.MAX_VALUE;
    for (final String line : lines) {
      if (!line.isBlank()) {
        indent = Math.min(indent, leadingSpaces(line));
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

  private static int leadingSpaces(final String line) {
    int spaces = 0;
    while (spaces < line.length() && line.charAt(spaces) == ' ') {
      spaces++;
    }
    return spaces;
  }
}
