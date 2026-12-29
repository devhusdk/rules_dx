package dx.java.maven;

import java.io.IOException;
import java.net.URI;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Collection;
import java.util.Iterator;
import java.util.List;
import java.util.NavigableMap;
import java.util.TreeMap;
import org.apache.maven.model.Repository;
import org.apache.maven.settings.Mirror;
import org.apache.maven.settings.Server;
import org.apache.maven.settings.Settings;
import org.apache.maven.settings.building.DefaultSettingsBuilderFactory;
import org.apache.maven.settings.building.DefaultSettingsBuildingRequest;
import org.apache.maven.settings.building.SettingsBuildingException;
import org.eclipse.aether.repository.RemoteRepository;
import org.eclipse.aether.util.repository.DefaultMirrorSelector;

/** The Maven repositories that the user's settings reach. */
final class Repositories {
  /** The layout of a repository. */
  private static final String LAYOUT = "default";

  /** The user's own copy of what Maven fetched. */
  private final Path local;

  /** The mirrors of the user's settings. */
  private final DefaultMirrorSelector mirrors = new DefaultMirrorSelector();

  /** Fetches files. */
  private final Downloads downloads;

  /** The poms fetched so far. */
  private final NavigableMap<String, Path> found = new TreeMap<>();

  private Repositories(final Settings settings) {
    final String folder = settings.getLocalRepository();
    this.local =
        folder == null
            ? Path.of(System.getProperty("user.home"), ".m2", "repository")
            : Path.of(folder);
    final Logins logins = new Logins();
    for (final Mirror mirror : settings.getMirrors()) {
      mirrors.add(mirror.getId(), mirror.getUrl(), LAYOUT, false, false, mirror.getMirrorOf(), "*");
      final Server server = settings.getServer(mirror.getId());
      if (server != null) {
        logins.add(URI.create(mirror.getUrl()), server.getUsername(), server.getPassword());
      }
    }
    this.downloads = new Downloads(logins);
  }

  static Repositories fromSettings() throws SettingsBuildingException {
    final DefaultSettingsBuildingRequest request = new DefaultSettingsBuildingRequest();
    request.setSystemProperties(System.getProperties());
    request.setUserSettingsFile(
        Path.of(System.getProperty("user.home"), ".m2", "settings.xml").toFile());
    return new Repositories(
        new DefaultSettingsBuilderFactory().newInstance().build(request).getEffectiveSettings());
  }

  static boolean isCentral(final String url) {
    return url != null && url.matches("https?://(repo1?\\.maven\\.(apache\\.)?org)/maven2/?");
  }

  String central() {
    final Repository central = new Repository();
    central.setId("central");
    central.setUrl("https://repo.maven.apache.org/maven2");
    return mirrored(central);
  }

  String mirrored(final Repository repository) {
    final RemoteRepository remote =
        new RemoteRepository.Builder(repository.getId(), LAYOUT, repository.getUrl()).build();
    final RemoteRepository mirror = mirrors.getMirror(remote);
    return mirror == null ? repository.getUrl() : mirror.getUrl();
  }

  Path pom(
      final Collection<String> urls,
      final String group,
      final String artifact,
      final String version)
      throws IOException {
    final String path =
        String.join(
            "/", group.replace('.', '/'), artifact, version, artifact + "-" + version + ".pom");
    final Path cached = local.resolve(path);
    if (Files.isRegularFile(cached)) {
      return cached;
    }
    Path file = found.get(path);
    if (file == null) {
      file = fetched(urls, path);
      if (file != null) {
        found.put(path, file);
      }
    }
    return file;
  }

  private Path fetched(final Collection<String> urls, final String path) throws IOException {
    final List<String> unusable = new ArrayList<>();
    Unfetched unfetched = null;
    Path file = null;
    for (final Iterator<String> url = urls.iterator(); file == null && url.hasNext(); ) {
      final String base = url.next();
      try {
        file = downloads.get(address(base, path));
      } catch (IllegalArgumentException error) {
        unusable.add(base);
      } catch (Unfetched error) {
        unfetched = error;
      }
    }
    if (file == null) {
      refuse(unfetched, unusable);
    }
    return file;
  }

  private static URI address(final String base, final String path) {
    return URI.create(base.endsWith("/") ? base + path : base + "/" + path);
  }

  private static void refuse(final Unfetched unfetched, final List<String> unusable)
      throws IOException {
    if (unfetched != null) {
      throw unfetched;
    }
    if (!unusable.isEmpty()) {
      throw new IOException(
          "the import cannot fetch from the repository " + String.join(", ", unusable));
    }
  }
}
