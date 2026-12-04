#pragma once

#include <QObject>

class BrowserTest : public QObject {
  Q_OBJECT

private slots:
  void modelSignalsTrackEdits();
  void modelExposesEdits();
  void catalogLoadsItsResource();
  void qmlDrivesTheModel();
  void qmlRecordsHistory();
  void persistsAcrossInstances();
  void rejectsCorruptStorage();
  void reportsUnwritableStorage();
  void translatesToGerman();
};
