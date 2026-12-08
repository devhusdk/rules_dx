package dx.docs.javadoc;

import com.google.common.collect.ImmutableMap;
import com.sun.source.tree.CompilationUnitTree;
import com.sun.source.util.DocTrees;
import com.sun.source.util.TreePath;
import dx.docs.jvm.ApiRecordWriter;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import javax.lang.model.element.Element;
import javax.lang.model.element.TypeElement;
import javax.tools.Diagnostic;
import jdk.javadoc.doclet.Reporter;

/** Collects the record entries of the declarations the walk reaches. */
final class SymbolSink {
  /** The compiler's doc tree utilities. */
  private final DocTrees trees;

  /** Resolves the comment of a declaration. */
  private final DocResolver docs;

  /** Collects the non-signature parts of an entry. */
  private final SymbolDetails details;

  /** The srcs manifest: absolute source path to the path the record names. */
  private final ImmutableMap<Path, String> files;

  /** Where problems are reported. */
  private final Reporter reporter;

  /** The entries collected so far. */
  private final List<ApiRecordWriter.Symbol> symbols = new ArrayList<>();

  /** Whether a declaration could not be located. */
  private boolean failed;

  /** Creates a sink that resolves comments with {@code docs} and reports to {@code reporter}. */
  /* default */ SymbolSink(
      final DocTrees trees,
      final DocResolver docs,
      final SymbolDetails details,
      final Map<Path, String> files,
      final Reporter reporter) {
    this.trees = trees;
    this.docs = docs;
    this.details = details;
    this.files = ImmutableMap.copyOf(files);
    this.reporter = reporter;
  }

  /** The entries collected so far. */
  /* default */ List<ApiRecordWriter.Symbol> collected() {
    return symbols;
  }

  /** Whether a declaration could not be located. */
  /* default */ boolean hasFailed() {
    return failed;
  }

  /** Adds the entry of one declaration, unless it has no source tree. */
  /* default */ void emit(
      final Element element, final SymbolHeader header, final TypeElement owner) {
    final TreePath path = trees.getPath(element);
    if (path == null) {
      return;
    }
    final CompilationUnitTree unit = path.getCompilationUnit();
    final SourceSpot spot = locate(unit, path);
    if (spot == null) {
      reporter.print(
          Diagnostic.Kind.ERROR,
          "cannot locate "
              + header.qualified()
              + " in the srcs manifest ("
              + SourceFacts.fileName(unit)
              + ")");
      failed = true;
      return;
    }
    symbols.add(details.symbol(element, header, owner, docs.resolve(element), spot));
  }

  private SourceSpot locate(final CompilationUnitTree unit, final TreePath path) {
    final String file = files.get(SourceFacts.absolutePath(unit));
    final long line = SourceFacts.lineOf(trees, unit, path);
    return file == null || line < 1 ? null : new SourceSpot(file, (int) line);
  }
}
