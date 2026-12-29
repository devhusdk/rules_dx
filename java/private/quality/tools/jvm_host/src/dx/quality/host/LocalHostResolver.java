package dx.quality.host;

import java.net.InetAddress;
import java.net.UnknownHostException;
import java.net.spi.InetAddressResolver;
import java.net.spi.InetAddressResolverProvider;
import java.util.stream.Stream;

/** Resolves the machine's own name to loopback, so no tool reports how a machine resolves it. */
public final class LocalHostResolver extends InetAddressResolverProvider {
  @Override
  public String name() {
    return LocalHostResolver.class.getName();
  }

  @Override
  public InetAddressResolver get(final Configuration configuration) {
    return new Resolver(configuration);
  }

  /** The resolver of the JDK for every name but the machine's own. */
  private record Resolver(Configuration configuration) implements InetAddressResolver {
    /** The loopback address. */
    private static final byte[] LOOPBACK = {127, 0, 0, 1};

    @Override
    public Stream<InetAddress> lookupByName(final String host, final LookupPolicy policy)
        throws UnknownHostException {
      return host.equals(configuration.lookupLocalHostName())
          ? Stream.of(InetAddress.getByAddress(host, LOOPBACK))
          : configuration.builtinResolver().lookupByName(host, policy);
    }

    @Override
    public String lookupByAddress(final byte[] address) throws UnknownHostException {
      return configuration.builtinResolver().lookupByAddress(address);
    }
  }
}
