package dx.quality.host;

import dx.quality.worker.Worker;
import java.util.List;

/**
 * Entry point: {@code HostMain @params}, or a Bazel persistent worker with {@code
 * --persistent_worker}.
 */
public final class HostMain {
  private HostMain() {}

  /** Runs the program. */
  public static void main(final String[] args) {
    System.exit(Worker.runJob("jvm_host", List.of(args), ToolHost::run));
  }
}
