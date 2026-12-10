#include "cuda/private/gpu/gpu_guard.h"

#ifdef _WIN32
#include <windows.h>

#include <basetsd.h>
#include <dbghelp.h>
#include <errhandlingapi.h>
#include <excpt.h>
#include <fileapi.h>
#include <handleapi.h>
#include <libloaderapi.h>
#include <minwinbase.h>
#include <minwindef.h>
#include <processenv.h>
#include <processthreadsapi.h>
#include <synchapi.h>
#include <winbase.h>
#include <winerror.h>
#include <winnt.h>

#include <array>
#include <charconv>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <string>
#include <string_view>
#include <system_error>
#include <utility>
#include <vector>

namespace {

constexpr DWORD kStackFrames = 24;
constexpr DWORD kAccessInfoCount = 2;
constexpr std::size_t kReportBytes = std::size_t{32} * 1024;
constexpr std::size_t kPathBytes = MAX_PATH;
constexpr ULONG kFirstVectoredHandler = 1;
constexpr std::size_t kCodeDigits = 8;
constexpr std::size_t kPointerDigits = sizeof(void *) * 2;
constexpr unsigned kNibbleBits = 4;
constexpr std::uint64_t kNibbleMask = 0xF;
constexpr std::uint64_t kDecimalBase = 10;
constexpr int kHexBase = 16;
constexpr std::string_view kHexDigits = "0123456789ABCDEF";
constexpr const char *kReplayVariable = "DX_GPU_GUARD_REPLAY";
constexpr std::string_view kReplayTag = "guard";
constexpr DWORD kLongPathChars = 32768;

std::uint64_t AddressValue(const void *address) {
  std::uintptr_t value = 0;
  std::memcpy(&value, static_cast<const void *>(&address), sizeof(value));
  return value;
}

template <std::size_t N> class FixedText {
public:
  void Text(std::string_view text) {
    for (const char c : text) {
      Put(c);
    }
  }

  void Hex(std::uint64_t value, std::size_t min_digits = 1) {
    Text("0x");
    Digits(value, min_digits);
  }

  void Pointer(std::uint64_t value) { Digits(value, kPointerDigits); }

  void Dec(std::uint64_t value) {
    std::array<char, sizeof(value) * 3> digits{};
    std::size_t count = 0;
    do {
      digits.at(count) = static_cast<char>('0' + (value % kDecimalBase));
      ++count;
      value /= kDecimalBase;
    } while (value != 0);
    PutReversed(digits, count);
  }

  [[nodiscard]] std::string_view View() const {
    return {buffer_.data(), size_};
  }

  [[nodiscard]] const char *CString() const { return buffer_.data(); }

private:
  void Digits(std::uint64_t value, std::size_t min_digits) {
    std::array<char, sizeof(value) * 2> digits{};
    std::size_t count = 0;
    do {
      digits.at(count) = kHexDigits.at(value & kNibbleMask);
      ++count;
      value >>= kNibbleBits;
    } while (value != 0 || count < min_digits);
    PutReversed(digits, count);
  }

  template <std::size_t M>
  void PutReversed(const std::array<char, M> &digits, std::size_t count) {
    while (count > 0) {
      --count;
      Put(digits.at(count));
    }
  }

  void Put(char c) {
    if (size_ + 1 < buffer_.size()) {
      buffer_.at(size_) = c;
      ++size_;
    }
  }

  std::array<char, N> buffer_{};
  std::size_t size_ = 0;
};

using Report = FixedText<kReportBytes>;

void Symbol(const void *address, Report &out) {
  SYMBOL_INFO_PACKAGE symbol{};
  symbol.si.SizeOfStruct = sizeof(SYMBOL_INFO);
  symbol.si.MaxNameLen = MAX_SYM_NAME;
  DWORD64 displacement = 0;
  HANDLE process = GetCurrentProcess();
  if (SymFromAddr(process, AddressValue(address), &displacement, &symbol.si) ==
      FALSE) {
    return;
  }
  out.Text(" symbol=");
  out.Text({&symbol.si.Name[0], symbol.si.NameLen});
  out.Text("+");
  out.Hex(displacement);
  IMAGEHLP_LINE64 line{};
  line.SizeOfStruct = sizeof(line);
  DWORD line_displacement = 0;
  if (SymGetLineFromAddr64(process, AddressValue(address), &line_displacement,
                           &line) != FALSE) {
    out.Text(" line=");
    out.Text(line.FileName);
    out.Text(":");
    out.Dec(line.LineNumber);
  }
}

void Frame(const void *address, Report &out) {
  std::array<char, kPathBytes> module{};
  std::string_view module_name = "unknown";
  std::uint64_t offset = 0;
  HMODULE handle = nullptr;
  if (GetModuleHandleExA(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS |
                             GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                         static_cast<LPCSTR>(address), &handle) != FALSE) {
    const DWORD length = GetModuleFileNameA(handle, module.data(),
                                            static_cast<DWORD>(module.size()));
    if (length != 0) {
      module_name = {module.data(), length};
    }
    offset = AddressValue(address) - AddressValue(handle);
  }
  out.Text("module=");
  out.Text(module_name);
  out.Text(" offset=");
  out.Hex(offset);
  out.Text(" address=");
  out.Pointer(AddressValue(address));
  Symbol(address, out);
}

#ifdef _M_ARM64
std::uint64_t Register(const CONTEXT &context, std::size_t offset) {
  std::array<unsigned char, sizeof(CONTEXT)> bytes{};
  std::memcpy(bytes.data(), &context, sizeof(CONTEXT));
  std::uint64_t value = 0;
  std::memcpy(&value, &bytes.at(offset), sizeof(value));
  return value;
}
#endif

void Describe(const EXCEPTION_POINTERS &info, Report &out) {
  const EXCEPTION_RECORD &record = *info.ExceptionRecord;
  out.Text("gpu-fault: code=");
  out.Hex(record.ExceptionCode, kCodeDigits);
  out.Text(" ");
  Frame(record.ExceptionAddress, out);
  out.Text("\n");
  const CONTEXT &context = *info.ContextRecord;
#ifdef _M_ARM64
  const std::array<std::pair<std::string_view, std::uint64_t>, 5> registers{{
      {"x0", Register(context, offsetof(CONTEXT, X0))},
      {"x1", Register(context, offsetof(CONTEXT, X1))},
      {"x2", Register(context, offsetof(CONTEXT, X2))},
      {"x3", Register(context, offsetof(CONTEXT, X3))},
      {"sp", context.Sp},
  }};
#else
  const std::array<std::pair<std::string_view, std::uint64_t>, 5> registers{{
      {"rcx", context.Rcx},
      {"rdx", context.Rdx},
      {"r8", context.R8},
      {"r9", context.R9},
      {"rsp", context.Rsp},
  }};
#endif
  out.Text("gpu-fault: regs");
  for (const auto &[name, value] : registers) {
    out.Text(" ");
    out.Text(name);
    out.Text("=");
    out.Hex(value);
  }
  out.Text("\n");
  if (record.NumberParameters >= kAccessInfoCount) {
    out.Text("gpu-fault: access=");
    out.Dec(record.ExceptionInformation[0]);
    out.Text(" target=");
    out.Hex(record.ExceptionInformation[1]);
    out.Text("\n");
  }
  std::array<void *, kStackFrames> stack{};
  const USHORT count =
      CaptureStackBackTrace(0, kStackFrames, stack.data(), nullptr);
  for (USHORT i = 0; i < count; ++i) {
    out.Text("gpu-fault: frame ");
    out.Dec(i);
    out.Text(" ");
    Frame(stack.at(i), out);
    out.Text("\n");
  }
}

void WriteAll(HANDLE file, std::string_view text) {
  DWORD written = 0;
  if (WriteFile(file, text.data(), static_cast<DWORD>(text.size()), &written,
                nullptr) == FALSE) {
    return;
  }
}

void WriteReport(std::string_view text) {
  WriteAll(GetStdHandle(STD_ERROR_HANDLE), text);
  std::array<char, kPathBytes> dir{};
  const DWORD length =
      GetEnvironmentVariableA("TEST_UNDECLARED_OUTPUTS_DIR", dir.data(),
                              static_cast<DWORD>(dir.size()));
  if (length == 0 || length >= dir.size()) {
    return;
  }
  FixedText<kPathBytes * 2> path;
  path.Text({dir.data(), length});
  path.Text("\\gpu_fault.txt");
  HANDLE file = CreateFileA(path.CString(), GENERIC_WRITE, 0, nullptr,
                            CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
  if (file == INVALID_HANDLE_VALUE) {
    return;
  }
  WriteAll(file, text);
  CloseHandle(file);
}

LONG CALLBACK OnFault(EXCEPTION_POINTERS *info) {
  if (info->ExceptionRecord->ExceptionCode == EXCEPTION_ACCESS_VIOLATION) {
    static Report report;
    report = Report{};
    Describe(*info, report);
    WriteReport(report.View());
  }
  return EXCEPTION_CONTINUE_SEARCH;
}

LONG WINAPI TerminateWithCode(EXCEPTION_POINTERS *info) {
  TerminateProcess(GetCurrentProcess(), info->ExceptionRecord->ExceptionCode);
  return EXCEPTION_EXECUTE_HANDLER;
}

struct Replay {
  bool child = false;
  std::vector<unsigned long> codes;
};

Replay ReadReplay() {
  Replay replay;
  const DWORD size = GetEnvironmentVariableA(kReplayVariable, nullptr, 0);
  if (size == 0) {
    return replay;
  }
  std::string value(size, '\0');
  const DWORD length =
      GetEnvironmentVariableA(kReplayVariable, value.data(), size);
  value.resize(length);
  std::string_view rest = value;
  if (rest.substr(0, kReplayTag.size()) != kReplayTag) {
    return replay;
  }
  rest.remove_prefix(kReplayTag.size());
  replay.child = true;
  while (!rest.empty() && rest.front() == ',') {
    rest.remove_prefix(1);
    unsigned long code = 0;
    const auto [end, error] =
        std::from_chars(rest.data(), rest.data() + rest.size(), code, kHexBase);
    if (error != std::errc{}) {
      replay.child = false;
      return replay;
    }
    replay.codes.push_back(code);
    rest.remove_prefix(static_cast<std::size_t>(end - rest.data()));
  }
  return replay;
}

const Replay &ChildReplay() {
  static const Replay replay = ReadReplay();
  return replay;
}

std::size_t NextCallIndex() {
  static std::size_t count = 0;
  return count++;
}

std::vector<unsigned long> &ParentResults() {
  static std::vector<unsigned long> results;
  return results;
}

std::string ReplayValue(const std::vector<unsigned long> &codes) {
  std::string value(kReplayTag);
  for (const unsigned long code : codes) {
    std::array<char, sizeof(code) * 2> digits{};
    const auto [end, error] = std::to_chars(
        digits.data(), digits.data() + digits.size(), code, kHexBase);
    value += ',';
    if (error == std::errc{}) {
      value.append(digits.data(), end);
    }
  }
  return value;
}

unsigned long LastErrorCode() {
  return static_cast<unsigned long>(HRESULT_FROM_WIN32(GetLastError()));
}

HANDLE InheritableCopy(HANDLE handle) {
  HANDLE copy = nullptr;
  if (DuplicateHandle(GetCurrentProcess(), handle, GetCurrentProcess(), &copy,
                      0, TRUE, DUPLICATE_SAME_ACCESS) == FALSE) {
    return nullptr;
  }
  return copy;
}

unsigned long RunChild(const std::vector<unsigned long> &codes) {
  std::vector<wchar_t> exe(kLongPathChars);
  const DWORD exe_length =
      GetModuleFileNameW(nullptr, exe.data(), static_cast<DWORD>(exe.size()));
  if (exe_length == 0 || exe_length >= exe.size()) {
    return LastErrorCode();
  }
  const std::wstring_view parent_command = GetCommandLineW();
  std::vector<wchar_t> command(parent_command.begin(), parent_command.end());
  command.push_back(L'\0');

  SECURITY_ATTRIBUTES inherit{};
  inherit.nLength = sizeof(inherit);
  inherit.bInheritHandle = TRUE;
  HANDLE null_out =
      CreateFileW(L"NUL", GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE,
                  &inherit, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, nullptr);
  HANDLE error_out = InheritableCopy(GetStdHandle(STD_ERROR_HANDLE));
  STARTUPINFOW startup{};
  startup.cb = sizeof(startup);
  startup.dwFlags = STARTF_USESTDHANDLES;
  startup.hStdInput = nullptr;
  startup.hStdOutput = null_out == INVALID_HANDLE_VALUE ? nullptr : null_out;
  startup.hStdError = error_out;

  PROCESS_INFORMATION child{};
  const std::string replay = ReplayValue(codes);
  unsigned long code = 0;
  if (SetEnvironmentVariableA(kReplayVariable, replay.c_str()) == FALSE ||
      CreateProcessW(exe.data(), command.data(), nullptr, nullptr, TRUE, 0,
                     nullptr, nullptr, &startup, &child) == FALSE) {
    code = LastErrorCode();
  } else {
    WaitForSingleObject(child.hProcess, INFINITE);
    DWORD exit_code = 0;
    code = GetExitCodeProcess(child.hProcess, &exit_code) == FALSE
               ? LastErrorCode()
               : exit_code;
    CloseHandle(child.hThread);
    CloseHandle(child.hProcess);
  }
  SetEnvironmentVariableA(kReplayVariable, nullptr);
  if (error_out != nullptr) {
    CloseHandle(error_out);
  }
  if (null_out != INVALID_HANDLE_VALUE) {
    CloseHandle(null_out);
  }
  return code;
}

unsigned long RunAsChild(const Replay &replay, std::size_t index,
                         void (*func)(void *), void *ctx) {
  if (index < replay.codes.size()) {
    const unsigned long code = replay.codes.at(index);
    if (code == 0) {
      func(ctx);
    }
    return code;
  }
  if (index == replay.codes.size()) {
    SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX |
                 SEM_NOOPENFILEERRORBOX);
    SetUnhandledExceptionFilter(&TerminateWithCode);
    func(ctx);
    TerminateProcess(GetCurrentProcess(), 0);
  }
  func(ctx);
  return 0;
}

} // namespace

extern "C" void dx_gpu_install_fault_handler(void) {
  SymInitialize(GetCurrentProcess(), nullptr, TRUE);
  AddVectoredExceptionHandler(kFirstVectoredHandler, &OnFault);
}

extern "C" unsigned long dx_gpu_guarded(void (*func)(void *), void *ctx) {
  const std::size_t index = NextCallIndex();
  const Replay &replay = ChildReplay();
  if (replay.child) {
    return RunAsChild(replay, index, func, ctx);
  }
  std::vector<unsigned long> &results = ParentResults();
  const unsigned long code = RunChild(results);
  results.push_back(code);
  if (code == 0) {
    func(ctx);
  }
  return code;
}

#else

extern "C" void dx_gpu_install_fault_handler(void) {}

extern "C" unsigned long dx_gpu_guarded(void (*func)(void *), void *ctx) {
  func(ctx);
  return 0;
}

#endif
