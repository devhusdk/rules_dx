#include <QTest>

#include "suites.h"

int main(int argc, char **argv) {
  OneTest one;
  Nothing nothing;
  return QTest::qExec(&one, argc, argv) + QTest::qExec(&nothing, argc, argv);
}
