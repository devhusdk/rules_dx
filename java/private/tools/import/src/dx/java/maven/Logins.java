package dx.java.maven;

import com.github.bazelbuild.rules_jvm_external.resolver.netrc.Netrc;
import java.net.Authenticator;
import java.net.PasswordAuthentication;
import java.net.URI;
import java.util.NavigableMap;
import java.util.TreeMap;

/** The user's logins, by host. */
final class Logins extends Authenticator {
  /** The login of each host. */
  private final NavigableMap<String, Netrc.Credential> credentials =
      new TreeMap<>(Netrc.fromUserHome().credentials());

  void add(final URI url, final String user, final String password) {
    final String host = url.getHost();
    if (host != null && user != null) {
      credentials.put(host, new Netrc.Credential(host, user, password, ""));
    }
  }

  @Override
  protected PasswordAuthentication getPasswordAuthentication() {
    final Netrc.Credential credential = credentials.get(getRequestingHost());
    return credential == null
        ? null
        : new PasswordAuthentication(credential.login(), credential.password().toCharArray());
  }
}
