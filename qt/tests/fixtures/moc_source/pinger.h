#ifndef DX_QT_MOC_SOURCE_PINGER_H
#define DX_QT_MOC_SOURCE_PINGER_H

#include <QObject>

#include "pinger_public.h"
#include "qt/tests/fixtures/moc_source/pinger_private.h"

class Pinger : public QObject {
  Q_OBJECT

public:
  void ping();

#ifdef DX_PINGER_PRIVATE_SIGNAL
signals:
  void privatePinged();
#endif

#ifdef DX_PINGER_PUBLIC_SIGNAL
signals:
  void publicPinged();
#endif
};

#endif
