#ifndef DX_QT_EMPTY_SUITES_H
#define DX_QT_EMPTY_SUITES_H

#include <QObject>

class Nothing : public QObject {
  Q_OBJECT
};

class OneTest : public QObject {
  Q_OBJECT

private slots:
  void passes();
};

class ObjectTest : public QObject {
  Q_OBJECT

private slots:
  void createsAnObject();
};

class SkippedSuite : public QObject {
  Q_OBJECT

private slots:
  void initTestCase();
  void fails();
};

#endif
