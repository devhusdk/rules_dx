#include "early_exit_test.h"

#include <QTest>
#include <cstdlib>

void EarlyExitTest::exitsBeforeTheSuiteEnds() {
  if (qEnvironmentVariableIsSet("EXIT_EARLY")) {
    std::exit(0);
  }
}

QTEST_APPLESS_MAIN(EarlyExitTest)
