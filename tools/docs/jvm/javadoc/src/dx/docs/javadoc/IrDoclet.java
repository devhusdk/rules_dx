package dx.docs.javadoc;

import com.sun.source.util.DocTrees;
import dx.docs.jvm.ApiRecordWriter;
import java.io.IOException;
import java.nio.file.Path;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Optional;
import java.util.Set;
import javax.lang.model.SourceVersion;
import javax.lang.model.util.Types;
import javax.tools.Diagnostic;
import jdk.javadoc.doclet.Doclet;
import jdk.javadoc.doclet.DocletEnvironment;
import jdk.javadoc.doclet.Reporter;

/** Writes the public API of the documented sources as "jvm api v1" records. */
public final class IrDoclet implements Doclet {
  /** Where problems are reported. */
  private Reporter reporter;

  /** The record to write. */
  private Path out;

  /** The srcs manifest to read. */
  private Path manifest;

  @Override
  public void init(final Locale locale, final Reporter reporter) {
    this.reporter = reporter;
  }

  @Override
  public String getName() {
    return "dx-ir";
  }

  @Override
  public Set<? extends Option> getSupportedOptions() {
    final Set<Option> options = new LinkedHashSet<>();
    options.add(new PathOption("--dx-out", path -> out = path));
    options.add(new PathOption("--dx-manifest", path -> manifest = path));
    return options;
  }

  @Override
  public SourceVersion getSupportedSourceVersion() {
    return SourceVersion.latest();
  }

  @Override
  public boolean run(final DocletEnvironment environment) {
    if (out == null || manifest == null) {
      reporter.print(Diagnostic.Kind.ERROR, "--dx-out and --dx-manifest are required");
      return false;
    }
    final Optional<Map<Path, String>> files = readManifest();
    if (files.isEmpty()) {
      return false;
    }
    final SymbolSink sink = walk(environment, files.get());
    return !sink.hasFailed() && write(sink.collected());
  }

  private Optional<Map<Path, String>> readManifest() {
    try {
      return Optional.of(SrcsManifest.read(manifest));
    } catch (IOException error) {
      reporter.print(Diagnostic.Kind.ERROR, "cannot read " + manifest + ": " + error.getMessage());
      return Optional.empty();
    }
  }

  private SymbolSink walk(final DocletEnvironment environment, final Map<Path, String> files) {
    final Types types = EnvironmentFacts.typesOf(environment);
    final DocTrees trees = EnvironmentFacts.treesOf(environment);
    final Names names = new Names(types);
    final DocResolver docs =
        new DocResolver(trees, names, EnvironmentFacts.elementsOf(environment), types);
    final SymbolSink sink = new SymbolSink(trees, docs, new SymbolDetails(names), files, reporter);
    new SymbolWalker(environment, names, sink).walk();
    return sink;
  }

  private boolean write(final List<ApiRecordWriter.Symbol> symbols) {
    try {
      ApiRecordWriter.write(out, "java", "javadoc", Runtime.version().toString(), symbols);
      return true;
    } catch (IOException error) {
      reporter.print(Diagnostic.Kind.ERROR, "cannot write " + out + ": " + error.getMessage());
      return false;
    }
  }
}
