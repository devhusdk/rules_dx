import java.io.File;
import java.nio.file.*;
import java.util.Random;

class CloneProbe {
  public static void main(String[] a) throws Exception {
    Path dir = Files.createDirectories(Path.of(a[0], "clone-probe"));
    Path src = dir.resolve("src");
    byte[] block = new byte[1 << 20];
    Random random = new Random(1);
    try (var out = Files.newOutputStream(src)) {
      for (int i = 0; i < 1024; i++) {
        random.nextBytes(block);
        out.write(block);
      }
    }
    Thread.sleep(5000);
    File volume = new File(a[0]);
    long before = volume.getFreeSpace();
    long start = System.nanoTime();
    for (int i = 0; i < 5; i++) {
      Files.copy(src, dir.resolve("copy" + i));
    }
    long ms = (System.nanoTime() - start) / 1_000_000;
    Thread.sleep(5000);
    System.out.printf(
        "%s five Files.copy of a 1.07 GB file took %d ms and %.2f GB of free space, java %s%n",
        a[0], ms, (before - volume.getFreeSpace()) / 1e9, Runtime.version());
    for (int i = 0; i < 5; i++) {
      Files.delete(dir.resolve("copy" + i));
    }
    Files.delete(src);
    Files.delete(dir);
  }
}
