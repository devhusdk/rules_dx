#include "cJSON.h"

double external_type_value(const char *text) {
  double value = cJSON_Parse(text);
  return value;
}
