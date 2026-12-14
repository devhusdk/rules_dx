#include <cstddef>
#include <cstdlib>
#include <exception>
#include <fstream>
#include <ios>
#include <iostream>
#include <iterator>
#include <memory>
#include <string>
#include <vector>

#ifdef _WIN32
#include <windows.h>

#include <fileapi.h>
#include <handleapi.h>
#include <minwinbase.h>
#include <minwindef.h>
#include <processenv.h>
#include <processthreadsapi.h>
#include <stringapiset.h>
#include <synchapi.h>
#include <winbase.h>
#include <winnls.h>
#include <winnt.h>
#else
#ifdef __APPLE__
#include <crt_externs.h>
#include <sys/fcntl.h>
#else
#include <fcntl.h>
#include <sys/types.h>
#endif
#include <spawn.h>
#include <sys/wait.h>
#include <unistd.h>
#endif

#include "rules_cc/cc/runfiles/runfiles.h"

namespace {

struct Result {
  int code;
  std::string out;
  std::string err;
};

std::string trimmed(std::string text) {
  while (!text.empty() && (text.back() == '\n' || text.back() == '\r')) {
    text.pop_back();
  }
  return text;
}

std::string slurp(const std::string &path) {
  std::ifstream in(path, std::ios::binary);
  return trimmed(std::string((std::istreambuf_iterator<char>(in)),
                             std::istreambuf_iterator<char>()));
}

#ifdef _WIN32
std::wstring widen(const std::string &text) {
  if (text.empty()) {
    return {};
  }
  const int size = MultiByteToWideChar(
      CP_UTF8, 0, text.data(), static_cast<int>(text.size()), nullptr, 0);
  std::wstring wide(static_cast<std::size_t>(size), L'\0');
  MultiByteToWideChar(CP_UTF8, 0, text.data(), static_cast<int>(text.size()),
                      wide.data(), size);
  return wide;
}

HANDLE open_log(const std::string &path) {
  SECURITY_ATTRIBUTES attrs{};
  attrs.nLength = sizeof(attrs);
  attrs.bInheritHandle = TRUE;
  return CreateFileW(widen(path).c_str(), GENERIC_WRITE, FILE_SHARE_READ,
                     &attrs, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
}

int spawn(const std::string &exe, const std::vector<std::string> &args,
          const std::string &out_path, const std::string &err_path) {
  std::wstring command = L"\"" + widen(exe) + L"\"";
  for (const std::string &arg : args) {
    command += L" \"" + widen(arg) + L"\"";
  }
  HANDLE out = open_log(out_path);
  HANDLE err = open_log(err_path);
  if (out == INVALID_HANDLE_VALUE || err == INVALID_HANDLE_VALUE) {
    return -1;
  }
  STARTUPINFOW startup{};
  startup.cb = sizeof(startup);
  startup.dwFlags = STARTF_USESTDHANDLES;
  startup.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
  startup.hStdOutput = out;
  startup.hStdError = err;
  PROCESS_INFORMATION process{};
  int code = -1;
  if (CreateProcessW(nullptr, command.data(), nullptr, nullptr, TRUE, 0,
                     nullptr, nullptr, &startup, &process) != 0) {
    WaitForSingleObject(process.hProcess, INFINITE);
    DWORD exit = 0;
    if (GetExitCodeProcess(process.hProcess, &exit) != 0) {
      code = static_cast<int>(exit);
    }
    CloseHandle(process.hProcess);
    CloseHandle(process.hThread);
  }
  CloseHandle(out);
  CloseHandle(err);
  return code;
}
#else
#ifdef __APPLE__
char **process_environment() { return *_NSGetEnviron(); }
#else
char **process_environment() { return environ; }
#endif

int spawn(const std::string &exe, const std::vector<std::string> &args,
          const std::string &out_path, const std::string &err_path) {
  std::vector<std::string> words = {exe};
  words.insert(words.end(), args.begin(), args.end());
  std::vector<char *> argv;
  argv.reserve(words.size() + 1);
  for (std::string &word : words) {
    argv.push_back(word.data());
  }
  argv.push_back(nullptr);
  posix_spawn_file_actions_t actions{};
  if (posix_spawn_file_actions_init(&actions) != 0) {
    return -1;
  }
  constexpr mode_t kMode = 0600;
  const int flags = O_WRONLY | O_CREAT | O_TRUNC;
  int code = -1;
  pid_t pid = 0;
  if (posix_spawn_file_actions_addopen(&actions, STDOUT_FILENO,
                                       out_path.c_str(), flags, kMode) == 0 &&
      posix_spawn_file_actions_addopen(&actions, STDERR_FILENO,
                                       err_path.c_str(), flags, kMode) == 0 &&
      posix_spawn(&pid, exe.c_str(), &actions, nullptr, argv.data(),
                  process_environment()) == 0) {
    int status = 0;
    if (waitpid(pid, &status, 0) == pid) {
      constexpr unsigned kSignalMask = 0x7fU;
      constexpr unsigned kExitShift = 8U;
      const auto raw = static_cast<unsigned>(status);
      code =
          (raw & kSignalMask) == 0U ? static_cast<int>(raw >> kExitShift) : -1;
    }
  }
  posix_spawn_file_actions_destroy(&actions);
  return code;
}
#endif

Result capture(const std::string &exe, const std::vector<std::string> &args,
               const std::string &tmp) {
  const std::string out_path = tmp + "/stdout.txt";
  const std::string err_path = tmp + "/stderr.txt";
  const int code = spawn(exe, args, out_path, err_path);
  return {code, slurp(out_path), slurp(err_path)};
}

int run_test(int argc, const char *const *argv) {
  if (argc != 2) {
    std::cerr << "usage: exit_codes_test MANIFEST\n";
    return 1;
  }
  std::string error;
  const std::unique_ptr<rules_cc::cc::runfiles::Runfiles> runfiles(
      rules_cc::cc::runfiles::Runfiles::CreateForTest(&error));
  if (runfiles == nullptr) {
    std::cerr << "runfiles: " << error << "\n";
    return 1;
  }
  const char *tmp_env = std::getenv("TEST_TMPDIR");
  if (tmp_env == nullptr) {
    std::cerr << "missing TEST_TMPDIR\n";
    return 1;
  }
  const std::string tmp = tmp_env;
  const std::string bin = runfiles->Rlocation(argv[1]);
  if (bin.empty()) {
    std::cerr << "missing manifest binary\n";
    return 1;
  }
  const std::string report = "lamp 4 x 1250 = 5000\n"
                             "cable 12 x 199 = 2388\n"
                             "fuse 0 x 35 = 0\n"
                             "total 7388\n"
                             "schema 2\n"
                             "digest 2d2cd74489c77bdd";
  const std::string usage = "usage: manifest [report | get NAME]";
  struct Case {
    std::vector<std::string> args;
    int code;
    std::string out;
    std::string err;
  };
  const std::vector<Case> cases = {
      {{}, 0, report, ""},
      {{"report"}, 0, report, ""},
      {{"get", "cable"}, 0, "cable 12 @ 199", ""},
      {{"get", "bulb"}, 4, "", "manifest: no item bulb"},
      {{"sell"}, 2, "", usage},
      {{"get"}, 2, "", usage},
  };
  int failures = 0;
  for (const Case &c : cases) {
    const Result got = capture(bin, c.args, tmp);
    if (got.code != c.code || got.out != c.out || got.err != c.err) {
      std::cerr << "FAIL: " << c.args.size() << " args -> " << got.code << " '"
                << got.out << "' '" << got.err << "' (want " << c.code << " '"
                << c.out << "' '" << c.err << "')\n";
      ++failures;
    }
  }
  return failures;
}

} // namespace

int main(int argc, const char *const *argv) {
  try {
    return run_test(argc, argv);
  } catch (const std::exception &error) {
    std::cerr << error.what() << '\n';
    return 1;
  }
}
