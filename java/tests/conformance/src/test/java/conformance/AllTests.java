package conformance;

import org.junit.runner.RunWith;
import org.junit.runners.Suite;
import org.junit.runners.Suite.SuiteClasses;

/** The AllTests fixture, a suite that leaves out a test class. */
@RunWith(Suite.class)
@SuiteClasses(ListedTest.class)
public final class AllTests {}
