package dx.quality.worker;

import java.io.IOException;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;

/** The {@code key=value} lines of one check request; keys may repeat. */
public final class Request {
  /** The values of each key seen, in request order. */
  private final Map<String, List<String>> values = new ConcurrentHashMap<>();

  private Request() {}

  /** Parses {@code lines}, which may only use {@code keys}. */
  public static Request parse(final List<String> lines, final String... keys) throws IOException {
    final Request request = new Request();
    final Set<String> allowed = Set.of(keys);
    for (final String line : lines) {
      if (!line.isEmpty()) {
        request.add(line, allowed);
      }
    }
    return request;
  }

  /** Every value of {@code key}. */
  public List<String> all(final String key) {
    return List.copyOf(values.getOrDefault(key, List.of()));
  }

  /** The last value of {@code key}, or null when it never appeared. */
  public String last(final String key) {
    final List<String> found = all(key);
    return found.isEmpty() ? null : found.get(found.size() - 1);
  }

  private void add(final String line, final Set<String> allowed) throws IOException {
    final int split = line.indexOf('=');
    if (split < 0) {
      throw new IOException("malformed request line: " + line);
    }
    final String key = line.substring(0, split);
    if (!allowed.contains(key)) {
      throw new IOException("unknown request key: " + key);
    }
    values.computeIfAbsent(key, ignored -> new ArrayList<>()).add(line.substring(split + 1));
  }
}
