package dx.docs.javadoc;

import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.List;
import java.util.function.Consumer;
import jdk.javadoc.doclet.Doclet;

/** A doclet option that takes one path. */
final class PathOption implements Doclet.Option {
  /** The name of the option on the command line. */
  private final String name;

  /** Receives the path the option was given. */
  private final Consumer<Path> sink;

  /** Creates an option called {@code name} that hands its path to {@code sink}. */
  /* default */ PathOption(final String name, final Consumer<Path> sink) {
    this.name = name;
    this.sink = sink;
  }

  @Override
  public int getArgumentCount() {
    return 1;
  }

  @Override
  public String getDescription() {
    return "a path written or read by the dx documentation adapter";
  }

  @Override
  public Kind getKind() {
    return Kind.OTHER;
  }

  @Override
  public List<String> getNames() {
    return List.of(name);
  }

  @Override
  public String getParameters() {
    return "<path>";
  }

  @Override
  public boolean process(final String option, final List<String> arguments) {
    sink.accept(Paths.get(arguments.get(0)));
    return true;
  }
}
