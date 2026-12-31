#ifndef DX_QT_QT_RUST_APP_LEDGER_TEST_H
#define DX_QT_QT_RUST_APP_LEDGER_TEST_H

#include <QObject>

class LedgerTest : public QObject {
  Q_OBJECT

private slots:
  void rustUpdatesProperties();
  void rustEmitsChangeSignals();
  void rustSignalsRejection();
  void rustRejectsOverflow();
  void qmlDrivesRust();
  void qmlCannotWriteRustProperty();
};

#endif
