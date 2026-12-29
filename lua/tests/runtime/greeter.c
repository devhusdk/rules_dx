#include "lauxlib.h"
#include "lua.h"

int luaopen_greeter(lua_State *state);

int luaopen_greeter(lua_State *state) {
  lua_pushliteral(state, "lua/tests/runtime/data.txt");
  return 1;
}
