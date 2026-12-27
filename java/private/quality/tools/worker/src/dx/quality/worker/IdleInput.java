package dx.quality.worker;

import java.io.FilterInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.time.Duration;
import java.util.concurrent.Future;
import java.util.concurrent.ScheduledThreadPoolExecutor;
import java.util.concurrent.TimeUnit;

/** A stream that runs a task once a read has waited on it for a delay. */
final class IdleInput extends FilterInputStream {
  /** How long a worker waits for its next request before it returns its unused heap. */
  private static final Duration HEAP_DELAY = Duration.ofSeconds(2);

  /** The thread that runs the task. */
  private final ScheduledThreadPoolExecutor timer =
      new ScheduledThreadPoolExecutor(1, IdleInput::daemon);

  /** How long a read waits before the task runs. */
  private final Duration delay;

  /** What runs while a read waits. */
  private final Runnable task;

  IdleInput(final InputStream input, final Duration delay, final Runnable task) {
    super(input);
    this.delay = delay;
    this.task = task;
  }

  /** Returns {@code input} read so that a worker waiting on it gives its unused heap back. */
  static InputStream releasingHeap(final InputStream input) {
    return new IdleInput(input, HEAP_DELAY, System::gc);
  }

  private static Thread daemon(final Runnable body) {
    final Thread thread = new Thread(body, "dx-idle");
    thread.setDaemon(true);
    return thread;
  }

  @Override
  public int read() throws IOException {
    final Future<?> pending = schedule();
    try {
      return super.read();
    } finally {
      pending.cancel(false);
    }
  }

  @Override
  public int read(final byte[] buffer, final int offset, final int length) throws IOException {
    final Future<?> pending = schedule();
    try {
      return super.read(buffer, offset, length);
    } finally {
      pending.cancel(false);
    }
  }

  @Override
  public void close() throws IOException {
    timer.shutdownNow();
    super.close();
  }

  private Future<?> schedule() {
    return timer.schedule(task, delay.toNanos(), TimeUnit.NANOSECONDS);
  }
}
