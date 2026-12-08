package dx.docs.javadoc;

/**
 * Where a declaration is written.
 *
 * @param file the source path as the srcs manifest names it
 * @param line the one-based line
 */
record SourceSpot(String file, int line) {}
