package dx.quality.javac;

import dx.quality.worker.Request;
import java.io.File;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;

/** Builds the javac command line of one check. */
final class JavacArguments {
  /** The prefix of Error Prone plugin arguments, which javac itself does not know. */
  private static final String PLUGIN_FLAG = "-Xep";

  private JavacArguments() {}

  /** The javac options for {@code request}, with class output under {@code classes}. */
  /* default */ static List<String> build(
      final Request request, final List<String> javacopts, final Path classes) throws IOException {
    final List<String> consumerFlags =
        javacopts.stream().filter(option -> option.startsWith(PLUGIN_FLAG)).toList();
    final List<String> args = new ArrayList<>(javacopts);
    args.removeAll(consumerFlags);
    args.addAll(
        List.of(
            "-XDshould-stop.ifError=FLOW",
            "-XDshould-stop.ifNoError=FLOW",
            "-d",
            classes.toString()));
    addPaths(args, request);
    addProcessors(args, request);
    addErrorProne(args, request.all("errorprone"), consumerFlags);
    return args;
  }

  private static void addPaths(final List<String> args, final Request request) {
    final List<String> classpath = request.all("classpath");
    if (!classpath.isEmpty()) {
      args.addAll(List.of("-classpath", String.join(File.pathSeparator, classpath)));
    }
    if (!request.all("bootclasspath").isEmpty()) {
      args.add("-Xlint:-options");
    }
  }

  private static void addProcessors(final List<String> args, final Request request) {
    final List<String> processors = request.all("processor");
    if (processors.isEmpty()) {
      args.add("-proc:none");
    } else {
      args.addAll(List.of("-processor", String.join(",", processors)));
    }
    final List<String> processorpath = request.all("processorpath");
    if (!processorpath.isEmpty()) {
      args.addAll(List.of("-processorpath", String.join(File.pathSeparator, processorpath)));
    }
  }

  private static void addErrorProne(
      final List<String> args, final List<String> flagFiles, final List<String> consumerFlags)
      throws IOException {
    final List<String> flags = new ArrayList<>();
    for (final String file : flagFiles) {
      flags.addAll(flagLines(Path.of(file)));
    }
    if (!flags.isEmpty()) {
      args.add("-XDcompilePolicy=simple");
      flags.addAll(consumerFlags);
      args.add("-Xplugin:ErrorProne " + String.join(" ", flags));
    }
  }

  private static List<String> flagLines(final Path file) throws IOException {
    return Files.readAllLines(file, StandardCharsets.UTF_8).stream()
        .map(String::strip)
        .filter(flag -> !flag.isEmpty())
        .toList();
  }
}
