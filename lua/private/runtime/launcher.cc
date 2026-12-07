#include <cctype>
#include <cstdlib>
#include <exception>
#include <fstream>
#include <iostream>
#include <map>
#include <memory>
#include <sstream>
#include <string>
#include <string_view>

extern "C" {
#include "lauxlib.h"
#include "lua.h"
#include "lualib.h"
}
#include "rules_cc/cc/runfiles/runfiles.h"

namespace {

using rules_cc::cc::runfiles::Runfiles;

constexpr std::string_view kEntrySuffix = ".luaentry";
constexpr const char *kModulesKey = "dx.lua.modules";
constexpr const char *kContextKey = "dx.lua.context";
constexpr const char *kCoverageModule = "dx_coverage";
constexpr size_t kExeSuffixLength = 4;
// LUA_GLIBK through LUA_UTF8LIBK: the low ten bits.
constexpr int kAllLibs = 0x3FF;

struct Entry {
  std::string main;
  std::string source_repo;
  std::map<std::string, std::string> modules;
};

struct Context {
  std::unique_ptr<Runfiles> runfiles;
  std::string source_repo;
  std::string main;
};

[[noreturn]] void Die(const std::string &message) {
  std::cerr << "lua: " << message << '\n';
  std::exit(1);
}

bool EndsWithExe(const std::string &path) {
  if (path.size() < kExeSuffixLength) {
    return false;
  }
  std::string tail = path.substr(path.size() - kExeSuffixLength);
  for (char &letter : tail) {
    letter =
        static_cast<char>(std::tolower(static_cast<unsigned char>(letter)));
  }
  return tail == ".exe";
}

std::string EntryPath(const std::string &argv0) {
  std::string base = argv0;
  if (EndsWithExe(base)) {
    base.resize(base.size() - kExeSuffixLength);
  }
  return base + std::string(kEntrySuffix);
}

bool ParseEntry(const std::string &text, Entry *entry, std::string *error) {
  std::istringstream input(text);
  std::string line;
  int number = 0;
  while (std::getline(input, line)) {
    ++number;
    if (!line.empty() && line.back() == '\r') {
      line.pop_back();
    }
    if (number == 1) {
      entry->main = line;
      continue;
    }
    if (number == 2) {
      entry->source_repo = line;
      continue;
    }
    if (line.empty()) {
      continue;
    }
    const size_t tab = line.find('\t');
    if (tab == std::string::npos || tab == 0 || tab + 1 == line.size()) {
      *error =
          "line " + std::to_string(number) + " is not <module>\\t<rlocation>";
      return false;
    }
    entry->modules[line.substr(0, tab)] = line.substr(tab + 1);
  }
  if (number < 2 || entry->main.empty()) {
    *error = "missing the main rlocation or the source repository line";
    return false;
  }
  return true;
}

Entry LoadEntry(const std::string &argv0) {
  const std::string path = EntryPath(argv0);
  const std::ifstream file(path, std::ifstream::binary);
  if (!file) {
    Die("cannot open entry file " + path);
  }
  std::stringstream text;
  text << file.rdbuf();
  Entry entry;
  std::string error;
  if (!ParseEntry(text.str(), &entry, &error)) {
    Die(path + ": " + error);
  }
  return entry;
}

Context *GetContext(lua_State *state) {
  lua_getfield(state, LUA_REGISTRYINDEX, kContextKey);
  auto *context = static_cast<Context *>(lua_touserdata(state, -1));
  lua_pop(state, 1);
  return context;
}

std::string Resolve(const Context &context, const std::string &rlocation) {
  return context.runfiles->Rlocation(rlocation, context.source_repo);
}

bool Readable(const std::string &path) {
  const std::ifstream file(path, std::ifstream::binary);
  return static_cast<bool>(file);
}

int PushMessage(lua_State *state, const std::string &message) {
  lua_pushstring(state, message.c_str());
  return 1;
}

int MapSearcher(lua_State *state) {
  const char *name = luaL_checkstring(state, 1);
  lua_getfield(state, LUA_REGISTRYINDEX, kModulesKey);
  lua_getfield(state, -1, name);
  if (lua_isnil(state, -1)) {
    return PushMessage(state, std::string("no module '") + name +
                                  "' in the deps of this target");
  }
  const std::string rlocation = lua_tostring(state, -1);
  const std::string path = Resolve(*GetContext(state), rlocation);
  if (path.empty() || !Readable(path)) {
    return PushMessage(state, std::string("module '") + name + "' maps to " +
                                  rlocation + ", which is not in the runfiles");
  }
  if (luaL_loadfilex(state, path.c_str(), "t") != LUA_OK) {
    const std::string detail = lua_tostring(state, -1);
    PushMessage(state, std::string("error loading module '") + name +
                           "' from file '" + path + "':\n\t" + detail);
    return lua_error(state);
  }
  lua_pushstring(state, path.c_str());
  return 2;
}

int RunfilesRlocation(lua_State *state) {
  const char *key = luaL_checkstring(state, 1);
  const std::string path = Resolve(*GetContext(state), key);
  if (path.empty()) {
    lua_pushnil(state);
  } else {
    lua_pushstring(state, path.c_str());
  }
  return 1;
}

int RunfilesSources(lua_State *state) {
  lua_newtable(state);
  lua_pushstring(state, GetContext(state)->main.c_str());
  lua_rawseti(state, -2, 1);
  lua_getfield(state, LUA_REGISTRYINDEX, kModulesKey);
  lua_Integer next = 2;
  lua_pushnil(state);
  while (lua_next(state, -2) != 0) {
    lua_rawseti(state, -4, next++);
  }
  lua_pop(state, 1);
  return 1;
}

int OpenRunfiles(lua_State *state) {
  lua_newtable(state);
  lua_pushcfunction(state, RunfilesRlocation);
  lua_setfield(state, -2, "rlocation");
  lua_pushcfunction(state, RunfilesSources);
  lua_setfield(state, -2, "sources");
  return 1;
}

void ConfigurePackage(lua_State *state, const Entry &entry, Context *context) {
  lua_pushlightuserdata(state, context);
  lua_setfield(state, LUA_REGISTRYINDEX, kContextKey);

  lua_newtable(state);
  for (const auto &[module, rlocation] : entry.modules) {
    lua_pushstring(state, rlocation.c_str());
    lua_setfield(state, -2, module.c_str());
  }
  lua_setfield(state, LUA_REGISTRYINDEX, kModulesKey);

  lua_getglobal(state, "package");
  lua_pushstring(state, "");
  lua_setfield(state, -2, "path");
  lua_pushstring(state, "");
  lua_setfield(state, -2, "cpath");

  lua_getfield(state, -1, "searchers");
  lua_rawgeti(state, -1, 1);
  lua_newtable(state);
  lua_insert(state, -2);
  lua_rawseti(state, -2, 1);
  lua_pushcfunction(state, MapSearcher);
  lua_rawseti(state, -2, 2);
  lua_setfield(state, -3, "searchers");
  lua_pop(state, 1);

  lua_getfield(state, -1, "preload");
  lua_pushcfunction(state, OpenRunfiles);
  lua_setfield(state, -2, "runfiles");
  lua_pop(state, 2);
}

int MessageHandler(lua_State *state) {
  const char *message = lua_tostring(state, 1);
  if (message == nullptr) {
    if (luaL_callmeta(state, 1, "__tostring") != 0 &&
        lua_type(state, -1) == LUA_TSTRING) {
      return 1;
    }
    PushMessage(state, std::string("(error object is a ") +
                           luaL_typename(state, 1) + " value)");
    message = lua_tostring(state, -1);
  }
  luaL_traceback(state, state, message, 1);
  return 1;
}

void SetArgs(lua_State *state, const std::string &script,
             const char *const *argv, int argc) {
  lua_createtable(state, argc, 2);
  lua_pushstring(state, argv[0]);
  lua_rawseti(state, -2, -1);
  lua_pushstring(state, script.c_str());
  lua_rawseti(state, -2, 0);
  for (int index = 1; index < argc; ++index) {
    lua_pushstring(state, argv[index]);
    lua_rawseti(state, -2, index);
  }
  lua_setglobal(state, "arg");
}

bool StartCoverage(lua_State *state) {
  lua_getglobal(state, "require");
  lua_pushstring(state, kCoverageModule);
  return lua_pcall(state, 1, 0, 0) == LUA_OK;
}

void ReportError(lua_State *state) {
  std::cerr << "lua: " << lua_tostring(state, -1) << '\n';
  lua_close(state);
}

int Run(int argc, const char *const *argv) {
  if (argc < 1 || argv[0] == nullptr || argv[0][0] == '\0') {
    Die("argv[0] is empty");
  }
  const Entry entry = LoadEntry(argv[0]);
  Context context;
  context.source_repo = entry.source_repo;
  context.main = entry.main;

  std::string error;
  context.runfiles.reset(Runfiles::Create(argv[0], entry.source_repo, &error));
  if (context.runfiles == nullptr) {
    Die("cannot open runfiles: " + error);
  }

  const std::string script = Resolve(context, entry.main);
  if (script.empty() || !Readable(script)) {
    Die("main chunk " + entry.main + " is not in the runfiles");
  }

  lua_State *state = luaL_newstate();
  // LCOV_EXCL_START - reason: allocation failure only, issue: 1375, policy:
  // docs/cli/commands/build-test-coverage.md
  if (state == nullptr) {
    Die("cannot create a Lua state");
  }
  // LCOV_EXCL_STOP - reason: end allocation failure, issue: 1375, policy:
  // docs/cli/commands/build-test-coverage.md
  lua_pushboolean(state, 1);
  lua_setfield(state, LUA_REGISTRYINDEX, "LUA_NOENV");
  luaL_openselectedlibs(state, kAllLibs, 0);
  ConfigurePackage(state, entry, &context);
  SetArgs(state, script, argv, argc);
  if (entry.modules.count(std::string(kCoverageModule)) != 0 &&
      !StartCoverage(state)) {
    ReportError(state);
    return 1;
  }

  lua_pushcfunction(state, MessageHandler);
  const int handler = lua_gettop(state);
  if (luaL_loadfilex(state, script.c_str(), "t") != LUA_OK) {
    ReportError(state);
    return 1;
  }
  for (int index = 1; index < argc; ++index) {
    lua_pushstring(state, argv[index]);
  }
  const int status = lua_pcall(state, argc - 1, 0, handler);
  if (status != LUA_OK) {
    ReportError(state);
    return 1;
  }
  lua_close(state);
  return 0;
}

} // namespace

int main(int argc, char *const *argv) {
  try {
    return Run(argc, argv);
  } catch (const std::exception &failure) {
    std::cerr << "lua: " << failure.what() << '\n';
  } catch (...) {
    std::cerr << "lua: unknown failure\n";
  }
  return 1;
}
