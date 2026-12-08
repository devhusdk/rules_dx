package dx.docs.javadoc;

import com.sun.source.tree.CompilationUnitTree;
import com.sun.source.tree.LineMap;
import com.sun.source.util.DocTrees;
import com.sun.source.util.SourcePositions;
import com.sun.source.util.TreePath;
import java.nio.file.Path;
import java.nio.file.Paths;
import javax.tools.JavaFileObject;

/** Reads where a tree path is written. */
final class SourceFacts {
  private SourceFacts() {}

  /** The absolute, normalized path of the file a unit was parsed from. */
  /* default */ static Path absolutePath(final CompilationUnitTree unit) {
    return Paths.get(fileOf(unit).toUri()).toAbsolutePath().normalize();
  }

  /** The name of the file a unit was parsed from. */
  /* default */ static String fileName(final CompilationUnitTree unit) {
    return fileOf(unit).getName();
  }

  /** The one-based line a path starts on, or zero when the position is unknown. */
  /* default */ static long lineOf(
      final DocTrees trees, final CompilationUnitTree unit, final TreePath path) {
    final long position = positionsOf(trees).getStartPosition(unit, path.getLeaf());
    return position < 0 ? 0 : lineMapOf(unit).getLineNumber(position);
  }

  private static JavaFileObject fileOf(final CompilationUnitTree unit) {
    return unit.getSourceFile();
  }

  private static LineMap lineMapOf(final CompilationUnitTree unit) {
    return unit.getLineMap();
  }

  private static SourcePositions positionsOf(final DocTrees trees) {
    return trees.getSourcePositions();
  }
}
