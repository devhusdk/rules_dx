#include <QString>
#include <cstdio>

int main() { std::puts(QString("hello from qt").toUtf8().constData()); }
