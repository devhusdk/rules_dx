#ifdef _WIN32
#include <windows.h>

#include <consoleapi.h>
#include <consoleapi3.h>
#include <processenv.h>
#include <winbase.h>
#include <winuser.h>

namespace {

struct HiddenConsole {
  HiddenConsole() {
    if (GetConsoleWindow() != nullptr) {
      return;
    }
    auto *const in = GetStdHandle(STD_INPUT_HANDLE);
    auto *const out = GetStdHandle(STD_OUTPUT_HANDLE);
    auto *const err = GetStdHandle(STD_ERROR_HANDLE);
    FreeConsole();
    AllocConsole();
    ShowWindow(GetConsoleWindow(), SW_HIDE);
    SetStdHandle(STD_INPUT_HANDLE, in);
    SetStdHandle(STD_OUTPUT_HANDLE, out);
    SetStdHandle(STD_ERROR_HANDLE, err);
  }
};

const HiddenConsole console_that_stops_qt_plugin_message_box;

} // namespace
#endif
