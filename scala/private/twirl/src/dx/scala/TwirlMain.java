package dx.scala;

import java.io.File;
import java.io.FileDescriptor;
import java.io.FileOutputStream;
import java.io.PrintStream;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import play.twirl.compiler.TemplateCompilationError;
import play.twirl.compiler.TwirlCompiler;
import play.twirl.parser.TwirlIO;
import scala.Option;
import scala.collection.immutable.Seq;
import scala.jdk.javaapi.CollectionConverters;

/** Writes the Scala source of each Twirl template into a directory. */
public final class TwirlMain {
  /** The folder that gets the Scala sources. */
  private final File output;

  /** The Scala version that compiles the sources. */
  private final String version;

  /** What every template imports. */
  private final Seq<String> imports;

  private TwirlMain(File output, String version, List<String> imports) {
    this.output = output;
    this.version = version;
    this.imports = CollectionConverters.asScala(imports).toSeq();
  }

  /** Reads the output directory, the Scala version, the imports and the templates from args. */
  public static void main(String[] args) {
    String version = args[1];
    int first = 3 + Integer.parseInt(args[2]);
    List<String> imports =
        new ArrayList<>(CollectionConverters.asJava(TwirlCompiler.defaultImports(version)));
    imports.addAll(Arrays.asList(args).subList(3, first));
    TwirlMain compiler = new TwirlMain(new File(args[0]), version, imports);
    List<String> errors = new ArrayList<>();
    for (int i = first; i < args.length; i += 3) {
      try {
        compiler.compile(args[i], args[i + 1]);
      } catch (TemplateCompilationError error) {
        errors.add(
            args[i + 2] + ":" + error.line() + ":" + error.column() + ": " + error.message());
      }
    }
    if (!errors.isEmpty()) {
      try (PrintStream err =
          new PrintStream(
              new FileOutputStream(FileDescriptor.err),
              /* autoFlush= */ true,
              StandardCharsets.UTF_8)) {
        err.println(String.join("\n", errors));
      }
      System.exit(1);
    }
  }

  private void compile(String template, String path) {
    String root = template.substring(0, template.length() - path.length() - 1);
    TwirlCompiler.compile(
        new File(template),
        new File(root),
        output,
        format(template.substring(template.lastIndexOf('.') + 1)),
        Option.apply(version),
        imports,
        CollectionConverters.asScala(List.<String>of()).toSeq(),
        TwirlIO.defaultCodec(),
        /* inclusiveDot= */ false);
  }

  private static String format(String extension) {
    return switch (extension) {
      case "html" -> "play.twirl.api.HtmlFormat";
      case "js" -> "play.twirl.api.JavaScriptFormat";
      case "txt" -> "play.twirl.api.TxtFormat";
      case "xml" -> "play.twirl.api.XmlFormat";
      default -> throw new IllegalArgumentException("no Twirl format for ." + extension);
    };
  }
}
