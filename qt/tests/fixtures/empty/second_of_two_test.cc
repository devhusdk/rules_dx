#include <QTest>

#include "suites.h"

int main(int argc, char **argv) {
  Nothing nothing;
  OneTest one;
  return QTest::qExec(&nothing, argc, argv) + QTest::qExec(&one, argc, argv);
}
