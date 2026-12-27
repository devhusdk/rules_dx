package dx.quality.worker;

import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.InterruptedIOException;
import java.time.Duration;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.atomic.AtomicInteger;

/** Self-checking test for {@link IdleInput}; exits non-zero on the first failed expectation. */
public final class IdleInputTest {
  private IdleInputTest() {}

  /** Runs the program. */
  public static void main(final String[] args) throws IOException {
    waitingReadRunsTheTask();
    answeredReadSkipsTheTask();
  }

  private static void waitingReadRunsTheTask() throws IOException {
    final CountDownLatch ran = new CountDownLatch(1);
    try (InputStream input = new IdleInput(endAfter(ran), Duration.ZERO, ran::countDown)) {
      final int count = input.read(new byte[1]);
      expect(count == -1, "the read returns once the task has run");
      expect(input.read() == -1, "a single byte read waits the same way");
    }
  }

  private static void answeredReadSkipsTheTask() throws IOException {
    final AtomicInteger runs = new AtomicInteger();
    try (InputStream input =
        new IdleInput(
            new ByteArrayInputStream(new byte[] {1, 2}),
            Duration.ofDays(1),
            runs::incrementAndGet)) {
      expect(input.read() == 1, "bytes pass through");
      final byte[] buffer = new byte[1];
      final int count = input.read(buffer);
      expect(count == 1 && buffer[0] == 2, "buffers pass through");
    }
    expect(runs.get() == 0, "no task before the delay");
  }

  private static InputStream endAfter(final CountDownLatch latch) {
    return new InputStream() {
      @Override
      public int read() throws IOException {
        try {
          latch.await();
        } catch (InterruptedException err) {
          final InterruptedIOException failure = new InterruptedIOException(err.getMessage());
          failure.initCause(err);
          throw failure;
        }
        return -1;
      }

      @Override
      public int read(final byte[] buffer, final int offset, final int length) throws IOException {
        return read();
      }
    };
  }

  private static void expect(final boolean condition, final String what) {
    if (!condition) {
      throw new AssertionError(what);
    }
  }
}
