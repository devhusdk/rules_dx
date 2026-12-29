#include "lua.h"
#include "luaconf.h"
#include "shout.h"

LUA_API int luaopen_shouter(lua_State *state);

int luaopen_shouter(lua_State *state) {
  lua_pushstring(state, dx_shout());
  return 1;
}
