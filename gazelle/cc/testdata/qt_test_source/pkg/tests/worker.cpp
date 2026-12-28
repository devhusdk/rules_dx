#include <QtCore/QObject>

class Worker : public QObject {
    Q_OBJECT
};

int run() { return 0; }

#include "worker.moc"
