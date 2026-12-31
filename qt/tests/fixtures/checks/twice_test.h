#ifndef DX_QT_CHECKS_TWICE_TEST_H
#define DX_QT_CHECKS_TWICE_TEST_H

#include <QObject>

class TwiceTest : public QObject {
  Q_OBJECT

private slots:
  void repeatsText();
};

#endif
