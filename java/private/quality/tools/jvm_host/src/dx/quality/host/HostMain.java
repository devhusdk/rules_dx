package dx.quality.host;

import dx.quality.worker.Worker;
import java.util.List;

/** Runs the tool host once or as a Bazel persistent worker, or writes the jars it loads. */
public final class HostMain {
  /** The first argument of a call that writes jars. */
  private static final String JARS = "jars";

  private HostMain() {}

  /** Runs the program. */
  public static void main(final String[] args) {
    final List<String> all = List.of(args);
    System.exit(
        !all.isEmpty() && all.get(0).equals(JARS)
            ? Worker.runJob(
                "jvm_host jars", all.subList(1, all.size()), (lines, jars) -> ToolJars.write(lines))
            : Worker.runJob("jvm_host", all, ToolHost::run));
  }
}
