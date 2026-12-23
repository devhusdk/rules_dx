package dx.quality.worker;

import java.io.IOException;
import java.nio.channels.FileChannel;
import java.nio.charset.StandardCharsets;
import java.nio.file.DirectoryStream;
import java.nio.file.FileVisitResult;
import java.nio.file.Files;
import java.nio.file.LinkOption;
import java.nio.file.Path;
import java.nio.file.SimpleFileVisitor;
import java.nio.file.StandardOpenOption;
import java.nio.file.attribute.BasicFileAttributes;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/**
 * The directory of one worker's copies. A lock marks it as used, which the system releases however
 * the worker ends, so that a later worker can delete what a killed one left.
 */
final class CopyDirectory {
  /** The name prefix of every such directory. */
  private static final String PREFIX = "dx-worker-jars-";

  /** The file a worker keeps locked in its directory; empty until the lock is held. */
  private static final String LOCK = "lock";

  /** The locked files of this process by directory; a closed or collected one is unlocked. */
  private static final Map<Path, FileChannel> HELD = new ConcurrentHashMap<>();

  /** Deletes a directory with everything in it. */
  private static final SimpleFileVisitor<Path> DELETION =
      new SimpleFileVisitor<>() {
        @Override
        public FileVisitResult visitFile(final Path file, final BasicFileAttributes attributes)
            throws IOException {
          Files.delete(file);
          return FileVisitResult.CONTINUE;
        }

        @Override
        public FileVisitResult postVisitDirectory(final Path directory, final IOException failure)
            throws IOException {
          Files.delete(directory);
          return FileVisitResult.CONTINUE;
        }
      };

  private CopyDirectory() {}

  /** A new directory in {@code parent}, after deleting those of workers that ended. */
  static Path create(final Path parent) throws IOException {
    final Path real = parent.toRealPath();
    final Path directory = Files.createTempDirectory(real, PREFIX);
    HELD.put(
        directory,
        FileChannel.open(
            directory.resolve(LOCK), StandardOpenOption.CREATE_NEW, StandardOpenOption.WRITE));
    HELD.get(directory).lock();
    HELD.get(directory).write(StandardCharsets.UTF_8.encode(LOCK));
    try (DirectoryStream<Path> found = Files.newDirectoryStream(real, PREFIX + "*")) {
      for (final Path other : found) {
        if (!HELD.containsKey(other)) {
          deleteEnded(other, directory);
        }
      }
    }
    return directory;
  }

  /**
   * Deletes {@code directory} if its worker ended. Another worker may be deleting it too, so what
   * fails is left to the next worker that starts.
   */
  private static void deleteEnded(final Path directory, final Path own) {
    try {
      if (Files.getOwner(own).equals(Files.getOwner(directory, LinkOption.NOFOLLOW_LINKS))
          && ended(directory.resolve(LOCK))) {
        Files.walkFileTree(directory, DELETION);
      }
    } catch (IOException ignored) {
      HELD.remove(directory);
    }
  }

  private static boolean ended(final Path marker) throws IOException {
    if (Files.size(marker) == 0) {
      return false;
    }
    try (FileChannel channel = FileChannel.open(marker, StandardOpenOption.WRITE)) {
      return channel.tryLock() != null;
    }
  }
}
