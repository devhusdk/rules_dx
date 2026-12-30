package dx.quality.pmd;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Collections;
import java.util.IdentityHashMap;
import java.util.List;
import java.util.Set;
import net.sourceforge.pmd.PMDConfiguration;
import net.sourceforge.pmd.lang.rule.Rule;
import net.sourceforge.pmd.lang.rule.RuleSet;
import net.sourceforge.pmd.lang.rule.RuleSetLoader;
import net.sourceforge.pmd.util.log.PmdReporter;
import org.slf4j.event.Level;

/** Self-checking test for the patched ruleset loader; exits non-zero on the first failure. */
public final class RuleSetReuseTest {
  private RuleSetReuseTest() {}

  /** Runs the program. */
  public static void main(final String[] args) throws IOException {
    final Path directory = Path.of(System.getenv("TEST_TMPDIR"));
    unchangedRulesetIsCopied(directory);
    sameContentAtAnotherPathIsCopied(directory);
    changedReferencedFileIsParsedAgain(directory);
    warningIsReportedOnEveryLoad(directory);
  }

  private static void unchangedRulesetIsCopied(final Path directory) throws IOException {
    final Path base = Rulesets.write(directory, "base.xml", Rulesets.definition("first message"));
    final Path top = Rulesets.write(directory, "top.xml", Rulesets.reference(base, 1));
    final RuleSet first = Rulesets.load(top);
    final RuleSet second = Rulesets.load(top);
    final RuleSet third = Rulesets.load(top);
    expect(
        same(second.getFileExclusions(), third.getFileExclusions()), "both loads copy one parse");
    for (final RuleSet copy : List.of(second, third)) {
      expect(summary(copy).equals(summary(first)), "a copy keeps every rule setting");
    }
    expect(!same(Rulesets.only(second), Rulesets.only(third)), "each load has its own rules");
    expect(
        !same(Rulesets.only(first), Rulesets.only(second)), "the first load is not shared either");
  }

  private static void sameContentAtAnotherPathIsCopied(final Path directory) throws IOException {
    final Path base = Rulesets.write(directory, "moved_base.xml", Rulesets.definition("moved"));
    final Path here = Rulesets.write(directory, "here.xml", Rulesets.reference(base, 1));
    final Path there = Rulesets.write(directory, "there.xml", Rulesets.reference(base, 1));
    Rulesets.load(here);
    final RuleSet first = Rulesets.load(here);
    Files.delete(here);
    final RuleSet second = Rulesets.load(there);
    expect(
        same(first.getFileExclusions(), second.getFileExclusions()), "both paths copy one parse");
  }

  private static void changedReferencedFileIsParsedAgain(final Path directory) throws IOException {
    final Path base = Rulesets.write(directory, "changed_base.xml", Rulesets.definition("before"));
    final Path top = Rulesets.write(directory, "changed_top.xml", Rulesets.reference(base, 1));
    expect(Rulesets.only(Rulesets.load(top)).getMessage().equals("before"), "the first message");
    Rulesets.write(directory, "changed_base.xml", Rulesets.definition("after"));
    expect(
        Rulesets.only(Rulesets.load(top)).getMessage().equals("after"),
        "an edited reference is read again");
  }

  private static void warningIsReportedOnEveryLoad(final Path directory) throws IOException {
    final Path base = Rulesets.write(directory, "twice_base.xml", Rulesets.definition("twice"));
    final Path top = Rulesets.write(directory, "twice_top.xml", Rulesets.reference(base, 2));
    expect(Rulesets.warnings(top) == 1, "the first load warns about the repeated reference");
    expect(Rulesets.warnings(top) == 1, "a later load warns about it again");
  }

  private static boolean same(final Object left, final Object right) {
    final Set<Object> identities = Collections.newSetFromMap(new IdentityHashMap<>());
    identities.add(left);
    return identities.contains(right);
  }

  private static String summary(final RuleSet ruleset) {
    final Rule rule = Rulesets.only(ruleset);
    return String.join(
        "|",
        ruleset.getName(),
        rule.getName(),
        rule.getMessage(),
        rule.getPriority().toString(),
        rule.getDescription());
  }

  private static void expect(final boolean condition, final String message) {
    if (!condition) {
      throw new AssertionError(message);
    }
  }

  /** Writes and loads the rulesets under test. */
  private static final class Rulesets {
    static Path write(final Path directory, final String name, final String text)
        throws IOException {
      return Files.writeString(directory.resolve(name), text);
    }

    static String definition(final String message) {
      return ruleset(
          "<rule name=\"Every\" language=\"java\" message=\""
              + message
              + "\" class=\"net.sourceforge.pmd.lang.rule.xpath.XPathRule\">"
              + "<description>Every class.</description><priority>3</priority>"
              + "<properties><property name=\"xpath\"><value>//ClassDeclaration</value>"
              + "</property></properties></rule>");
    }

    static String reference(final Path base, final int times) {
      final String rule = "<rule ref=\"" + base + "/Every\"><priority>1</priority></rule>";
      return ruleset(rule.repeat(times));
    }

    static String ruleset(final String rules) {
      return "<?xml version=\"1.0\"?><ruleset name=\"reuse\" "
          + "xmlns=\"http://pmd.sourceforge.net/ruleset/2.0.0\">"
          + "<description>Reuse.</description>"
          + rules
          + "</ruleset>";
    }

    static RuleSet load(final Path ruleset) {
      return new RuleSetLoader().loadFromResource(ruleset.toString());
    }

    static Rule only(final RuleSet ruleset) {
      return ruleset.getRules().iterator().next();
    }

    static int warnings(final Path ruleset) {
      final CountingReporter reporter = new CountingReporter();
      final PMDConfiguration configuration = new PMDConfiguration();
      configuration.setReporter(reporter);
      RuleSetLoader.fromPmdConfig(configuration).loadFromResource(ruleset.toString());
      return reporter.warnings;
    }
  }

  /** Counts the warnings PMD reports. */
  private static final class CountingReporter implements PmdReporter {
    /** Warnings reported so far. */
    private int warnings;

    @Override
    public boolean isLoggable(final Level level) {
      return true;
    }

    @Override
    public void logEx(
        final Level level, final String message, final Object[] arguments, final Throwable error) {
      if (level == Level.WARN) {
        warnings++;
      }
    }

    @Override
    public int numErrors() {
      return 0;
    }
  }
}
