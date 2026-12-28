package dx.java.lock;

import com.github.bazelbuild.rules_jvm_external.resolver.Resolver;
import com.github.bazelbuild.rules_jvm_external.resolver.cmd.AbstractMain;
import com.github.bazelbuild.rules_jvm_external.resolver.events.EventListener;
import com.github.bazelbuild.rules_jvm_external.resolver.maven.MavenResolver;
import com.github.bazelbuild.rules_jvm_external.resolver.netrc.Netrc;
import java.util.Arrays;

/** Writes the lock file of a set of Maven libraries. */
public final class MavenLock extends AbstractMain {
  /** The collector otherwise leaves out the dependencies of a version that a range chooses. */
  private static final String SKIPPER = "aether.dependencyCollector.bf.skipper";

  /** Which version of a library wins. */
  private final PinningResolver.Rule rule;

  private MavenLock(final PinningResolver.Rule rule) {
    this.rule = rule;
  }

  /** Takes the version rule, then the arguments of the resolver of rules_jvm_external. */
  public static void main(final String[] args) {
    System.setProperty(SKIPPER, "false");
    new MavenLock(PinningResolver.Rule.valueOf(args[0]))
        .doMain(Arrays.copyOfRange(args, 1, args.length));
  }

  @Override
  public Resolver getResolver(
      final Netrc netrc, final int maxThreads, final EventListener listener) {
    return new PinningResolver(new MavenResolver(netrc, maxThreads, listener), rule);
  }
}
