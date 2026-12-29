package dx.java.maven;

import java.io.IOException;
import java.net.Authenticator;
import java.net.HttpURLConnection;
import java.net.ProxySelector;
import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.util.List;
import java.util.Locale;
import java.util.Objects;
import java.util.concurrent.TimeUnit;
import java.util.stream.Stream;

/** Fetches files over HTTP, and asks again when a server cannot answer yet. */
final class Downloads {
  /** How long a connection may take. */
  private static final Duration CONNECT = Duration.ofSeconds(30);

  /** How long one file may take. */
  private static final Duration TRANSFER = Duration.ofMinutes(5);

  /** The longest pause before the next attempt, in seconds. */
  private static final long LONGEST_PAUSE = 60;

  /** How often a busy server is asked. */
  private static final int ATTEMPTS = 7;

  /** The answer of a server that got too many requests. */
  private static final int TOO_MANY = 429;

  /** The port of a proxy that names none. */
  private static final int PROXY_PORT = 80;

  /** The client that sends every request. */
  private final HttpClient client;

  Downloads(final Authenticator logins) {
    proxy("https");
    proxy("http");
    this.client =
        HttpClient.newBuilder()
            .connectTimeout(CONNECT)
            .followRedirects(HttpClient.Redirect.NORMAL)
            .proxy(ProxySelector.getDefault())
            .authenticator(logins)
            .build();
  }

  private static void proxy(final String scheme) {
    final String variable = scheme + "_proxy";
    final List<String> set =
        Stream.of(variable, variable.toUpperCase(Locale.ROOT))
            .map(System::getenv)
            .filter(value -> value != null && !value.isEmpty())
            .toList();
    if (!set.isEmpty() && System.getProperty(scheme + ".proxyHost") == null) {
      final String first = set.get(0);
      final URI proxy = URI.create(first.contains("://") ? first : "http://" + first);
      final int port = proxy.getPort() < 0 ? PROXY_PORT : proxy.getPort();
      System.setProperty(scheme + ".proxyHost", proxy.getHost());
      System.setProperty(scheme + ".proxyPort", Integer.toString(port));
    }
  }

  Path get(final URI uri) throws IOException {
    if (Objects.equals(uri.getScheme(), "file")) {
      final Path file = Path.of(uri);
      return Files.isRegularFile(file) ? file : null;
    }
    final Path file = Files.createTempFile("dx", ".pom");
    final int status = status(uri, file);
    if (status == HttpURLConnection.HTTP_OK) {
      return file;
    }
    if (status == HttpURLConnection.HTTP_NOT_FOUND || status == HttpURLConnection.HTTP_GONE) {
      return null;
    }
    throw new Unfetched(uri + " answered " + status);
  }

  private int status(final URI uri, final Path file) throws Unfetched {
    try {
      return answer(HttpRequest.newBuilder(uri).timeout(TRANSFER).build(), file);
    } catch (InterruptedException error) {
      Thread.currentThread().interrupt();
      throw new Unfetched(uri + " was interrupted", error);
    } catch (IOException error) {
      throw new Unfetched(uri + " failed: " + error, error);
    }
  }

  private int answer(final HttpRequest request, final Path file)
      throws IOException, InterruptedException {
    HttpResponse<Path> response = client.send(request, HttpResponse.BodyHandlers.ofFile(file));
    long pause = 1;
    for (int attempt = 1; attempt < ATTEMPTS && busy(response.statusCode()); attempt++) {
      TimeUnit.SECONDS.sleep(Math.min(Math.max(pause, asked(response)), LONGEST_PAUSE));
      pause *= 2;
      response = client.send(request, HttpResponse.BodyHandlers.ofFile(file));
    }
    return response.statusCode();
  }

  private static boolean busy(final int status) {
    return status == TOO_MANY
        || status == HttpURLConnection.HTTP_CLIENT_TIMEOUT
        || status == HttpURLConnection.HTTP_INTERNAL_ERROR
        || status == HttpURLConnection.HTTP_BAD_GATEWAY
        || status == HttpURLConnection.HTTP_UNAVAILABLE
        || status == HttpURLConnection.HTTP_GATEWAY_TIMEOUT;
  }

  private static long asked(final HttpResponse<Path> response) {
    return response
        .headers()
        .firstValue("Retry-After")
        .filter(value -> value.matches("\\d{1,4}"))
        .map(Long::valueOf)
        .orElse(0L);
  }
}
