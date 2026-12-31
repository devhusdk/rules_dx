#ifndef DX_QT_QT_APP_APP_COUNTER_TEST_H
#define DX_QT_QT_APP_APP_COUNTER_TEST_H

#include <QObject>

class CounterTest : public QObject {
  Q_OBJECT

private slots:
  void incrementsByStep();
  void notifiesOnChange();
  void evaluatesTheQmlModule();
  void loadsQtQmlModelsFromTheImportPath();
};

#endif
