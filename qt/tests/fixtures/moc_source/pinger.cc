#include "qt/tests/fixtures/moc_source/pinger.h"

#include "qt/tests/fixtures/moc_source/pinger_api.h"

void Pinger::ping() {
  emit privatePinged();
  emit publicPinged();
}

int countPings() {
  Pinger pinger;
  int heard = 0;
  QObject::connect(&pinger, &Pinger::privatePinged, [&heard] { ++heard; });
  QObject::connect(&pinger, &Pinger::publicPinged, [&heard] { ++heard; });
  pinger.ping();
  return heard;
}
