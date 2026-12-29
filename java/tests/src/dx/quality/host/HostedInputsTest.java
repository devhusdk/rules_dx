package dx.quality.host;

import static dx.quality.checktest.CheckTestSupport.expect;
import static dx.quality.checktest.CheckTestSupport.write;
import static dx.quality.checktest.CompilerChecks.runfile;

import dx.quality.checktest.CheckTestSupport;
import dx.quality.checktest.HeldInputs;
import dx.quality.worker.JarCopies;
import dx.quality.worker.JsonText;
import dx.quality.worker.Worker;
import java.io.BufferedReader;
import java.io.File;
import java.io.FileDescriptor;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStreamReader;
import java.io.OutputStream;
import java.io.Writer;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.regex.Pattern;
import java.util.stream.Collectors;

/** Tests that a host keeps no input of the tools it runs open. */
public final class HostedInputsTest {
  /** The first argument of the host process, before the directory of its copies. */
  private static final String HOST_MODE = "--persistent_worker";

  /** The first argument of the process that calls a tool, as quality_exec does. */
  private static final String CALL_MODE = "call";

  /** The request line prefix of one argument of the calling process. */
  private static final String ARG = "arg=";

  /** The name of a Kotlin source and what a report on it contains. */
  private static final String KOTLIN = "Held.kt";

  /** The name of a Java source and what a report on it contains. */
  private static final String JAVA = "Held.java";

  /** Separates the jars of one environment variable. */
  private static final Pattern SPACE = Pattern.compile(" ");

  /** How often the host runs each tool, on the same files in a new directory. */
  private static final int RUNS = 2;

  private HostedInputsTest() {}

  /** A tool, what its output contains, and its arguments once its inputs are in a directory. */
  private record Tool(String name, String entry, String output, Arguments arguments) {}

  /** Stages the inputs of one run and returns the tool's arguments. */
  @FunctionalInterface
  private interface Arguments {
    /** Stages the inputs in {@code directory}. */
    List<String> in(Path directory) throws IOException;
  }

  /** Runs the test, or a process it starts. */
  public static void main(final String[] args) throws IOException, InterruptedException {
    if (args[0].equals(HOST_MODE)) {
      try (OutputStream out = new FileOutputStream(FileDescriptor.out)) {
        Worker.serveJobs("jvm_host", System.in, out, JarCopies.in(Path.of(args[1])), ToolHost::run);
      }
      System.exit(0);
    }
    if (args[0].equals(CALL_MODE)) {
      call(Path.of(args[1]), List.of(args).subList(2, args.length));
      return;
    }
    final Path dir = Files.createTempDirectory("hosted_inputs_test").toRealPath();
    final String java = ProcessHandle.current().info().command().orElseThrow();
    final List<String> self =
        List.of("-cp", System.getProperty("java.class.path"), HostedInputsTest.class.getName());
    final List<String> command = new ArrayList<>(List.of(java));
    command.addAll(List.of(args));
    command.addAll(self);
    final Path copies = Files.createDirectory(dir.resolve("copies"));
    command.addAll(List.of(HOST_MODE, copies.toString()));
    final Process host =
        new ProcessBuilder(command).redirectError(ProcessBuilder.Redirect.INHERIT).start();
    final List<String> caller = new ArrayList<>(List.of("exec=" + java));
    self.forEach(arg -> caller.add(ARG + arg));
    try (Writer requests = host.outputWriter(StandardCharsets.UTF_8);
        BufferedReader answers = host.inputReader(StandardCharsets.UTF_8)) {
      for (final Tool tool : tools()) {
        for (int i = 0; i < RUNS; i++) {
          final Path inputs = Files.createDirectory(dir.resolve(tool.name() + i));
          final Path answer = inputs.resolve("answer");
          requests.write(HeldInputs.message(request(tool, caller, inputs, answer)));
          requests.flush();
          final String done = String.valueOf(answers.readLine());
          expect(done.contains("\"exitCode\":0"), tool.name() + " is answered", done);
          final String ran = Files.readString(answer);
          expect(
              ran.startsWith("ran ") && ran.contains(tool.output()),
              tool.name() + " reports " + tool.output(),
              ran);
          expect(!ran.contains(HeldInputs.COPIES), tool.name() + " names its inputs", ran);
          HeldInputs.release(host.pid(), inputs);
        }
      }
    }
    host.waitFor();
    CheckTestSupport.ok();
  }

  private static List<String> request(
      final Tool tool, final List<String> caller, final Path inputs, final Path answer)
      throws IOException {
    final List<String> request = new ArrayList<>(caller);
    request.addAll(List.of(ARG + CALL_MODE, ARG + answer, ARG + tool.name()));
    tool.arguments().in(inputs).forEach(arg -> request.add(ARG + arg));
    request.add("binary=" + tool.name());
    request.add("entry=" + tool.entry());
    final List<String> jars = new ArrayList<>();
    for (final Path jar : runfiles(tool.name())) {
      jars.add(HeldInputs.stage(jar, inputs.resolve("tool" + jars.size())).toString());
    }
    request.add("classpath=" + String.join("\t", jars));
    return request;
  }

  private static List<Tool> tools() {
    return List.of(
        new Tool(
            "KTFMT",
            "com.facebook.ktfmt.cli.Main.main",
            KOTLIN,
            directory ->
                List.of(
                    "--kotlinlang-style",
                    "--dry-run",
                    write(directory, KOTLIN, "fun   held() = 1\n").toString())),
        new Tool(
            "DETEKT",
            "io.gitlab.arturbosch.detekt.cli.Main.main",
            KOTLIN,
            directory ->
                List.of(
                    "--config",
                    staged("DETEKT_CONFIG", directory),
                    "--input",
                    write(directory, KOTLIN, "fun held() {}\n").toString())),
        new Tool(
            "GOOGLE_JAVA_FORMAT",
            "com.google.googlejavaformat.java.Main.main",
            JAVA,
            directory ->
                List.of("--dry-run", write(directory, JAVA, "class   Held {}\n").toString())),
        new Tool(
            "PMD",
            "net.sourceforge.pmd.cli.PmdCli.mainWithoutExit",
            JAVA,
            directory ->
                List.of(
                    "check",
                    "--dir",
                    write(directory, JAVA, "class Held { void held() {} }\n").toString(),
                    "--format",
                    "sarif",
                    "--rulesets",
                    staged("PMD_CONFIG", directory))),
        new Tool(
            "SPOTBUGS",
            "edu.umd.cs.findbugs.LaunchAppropriateUI.main",
            "NP_ALWAYS_NULL",
            directory ->
                List.of(
                    "-textui",
                    "-low",
                    "-sarif",
                    "-auxclasspath",
                    classpath(directory),
                    staged("DIRTY_JAR", directory))),
        new Tool(
            "SCALAFIX",
            "scalafix.cli.Cli.main",
            "Pure.scala",
            directory -> {
              final Path source = Path.of(runfile("SCALA_SOURCE"));
              final Path root = directory.resolve("root");
              return List.of(
                  "--check",
                  "--no-stale-semanticdb",
                  "--config",
                  write(
                          directory,
                          "scalafix.conf",
                          """
                          rules = [ExplicitResultTypes, DisableSyntax]
                          DisableSyntax.regex = ["pure"]
                          """)
                      .toString(),
                  "--sourceroot",
                  root.toString(),
                  "--classpath",
                  classpath(directory),
                  HeldInputs.stage(
                          source,
                          root.resolve("scala/tests/fixtures/adopt_scala/src/main/scala/solo"))
                      .toString());
            }));
  }

  private static String staged(final String variable, final Path directory) throws IOException {
    return HeldInputs.stage(Path.of(runfile(variable)), directory).toString();
  }

  /** Stages the Scala target's jar and its library, and returns them as a classpath. */
  private static String classpath(final Path directory) throws IOException {
    final List<String> jars = new ArrayList<>();
    for (final Path jar : runfiles("SCALA")) {
      if (jar.toString().endsWith(".jar")) {
        final Path own = directory.resolve("classpath" + jars.size());
        jars.add(HeldInputs.stage(jar, own).toString());
      }
    }
    return String.join(File.pathSeparator, jars);
  }

  private static List<Path> runfiles(final String name) {
    return SPACE
        .splitAsStream(System.getenv(name + "_JARS"))
        .map(path -> Path.of(System.getenv("TEST_SRCDIR"), path))
        .toList();
  }

  /** Calls the tool {@code argv} names and writes the host's answer to {@code file}. */
  private static void call(final Path file, final List<String> argv) throws IOException {
    final String asked =
        argv.stream()
            .map(JsonText::quote)
            .collect(
                Collectors.joining(
                    ",",
                    "{\"argv\":[",
                    "],\"cwd\":" + JsonText.quote(String.valueOf(file.getParent())) + "}\n"));
    try (OutputStream out = new FileOutputStream(FileDescriptor.out);
        BufferedReader in =
            new BufferedReader(new InputStreamReader(System.in, StandardCharsets.ISO_8859_1))) {
      out.write(asked.getBytes(StandardCharsets.UTF_8));
      out.flush();
      final String ran = String.valueOf(in.readLine());
      final int[] sizes =
          Arrays.stream(SPACE.split(ran.substring("ran ".length())))
              .mapToInt(Integer::parseInt)
              .toArray();
      final char[] output = new char[sizes[1] + sizes[2]];
      int read = 0;
      while (read < output.length) {
        read += in.read(output, read, output.length - read);
      }
      Files.writeString(file, ran + "\n" + new String(output), StandardCharsets.UTF_8);
    }
  }
}
