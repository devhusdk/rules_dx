#include <array>
#include <cstddef>
#include <node_api.h>

namespace {

napi_value Add(napi_env env, napi_callback_info info) {
  std::array<napi_value, 2> args{};
  std::size_t argc = args.size();
  napi_get_cb_info(env, info, &argc, args.data(), nullptr, nullptr);
  double left = 0;
  double right = 0;
  napi_get_value_double(env, args.front(), &left);
  napi_get_value_double(env, args.back(), &right);
  napi_value sum{};
  napi_create_double(env, left + right, &sum);
  return sum;
}

} // namespace

NAPI_MODULE_INIT() {
  napi_value add{};
  napi_create_function(env, "add", NAPI_AUTO_LENGTH, Add, nullptr, &add);
  napi_set_named_property(env, exports, "add", add);
  return exports;
}
