#include "lua.h"
#include "luaconf.h"

LUA_API int luaopen_greeter(lua_State *state);

int luaopen_greeter(lua_State *state) {
  lua_pushliteral(state, "lua/tests/runtime/data.txt");
  return 1;
}
