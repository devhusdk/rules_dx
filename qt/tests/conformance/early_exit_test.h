#pragma once

#include <QObject>

class EarlyExitTest : public QObject {
  Q_OBJECT

 private slots:
  void exitsBeforeTheSuiteEnds();
};
