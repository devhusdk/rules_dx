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
#include <winnt.h>

#include <array>
#include <atomic>
#include <bit>
#include <cstddef>
#include <cstdint>
#include <mutex>
#include <string_view>
#include <utility>

namespace {

constexpr DWORD kStackFrames = 24;
constexpr DWORD kAccessInfoCount = 2;
constexpr std::size_t kReportBytes = std::size_t{32} * 1024;
constexpr std::size_t kPathBytes = MAX_PATH;
constexpr ULONG kFirstVectoredHandler = 1;
constexpr std::size_t kCodeDigits = 8;
constexpr unsigned kNibbleBits = 4;
constexpr std::uint64_t kNibbleMask = 0xF;
constexpr std::uint64_t kDecimalBase = 10;
constexpr std::string_view kHexDigits = "0123456789ABCDEF";

std::uint64_t AddressValue(const void *address) {
  return std::bit_cast<std::uintptr_t>(address);
}

template <std::size_t N> class FixedText {
public:
  void Text(std::string_view text) {
    for (const char c : text) {
      Put(c);
    }
  }

  void Hex(std::uint64_t value, std::size_t min_digits = 1) {
    std::array<char, sizeof(value) * 2> digits{};
    std::size_t count = 0;
    do {
      digits.at(count) = kHexDigits.at(value & kNibbleMask);
      ++count;
      value >>= kNibbleBits;
    } while (value != 0 || count < min_digits);
    Text("0x");
    while (count > 0) {
      --count;
      Put(digits.at(count));
    }
  }

  void Dec(std::uint64_t value) {
    std::array<char, sizeof(value) * 3> digits{};
    std::size_t count = 0;
    do {
      digits.at(count) = static_cast<char>('0' + (value % kDecimalBase));
      ++count;
      value /= kDecimalBase;
    } while (value != 0);
    while (count > 0) {
      --count;
      Put(digits.at(count));
    }
  }

  [[nodiscard]] std::string_view View() const {
    return {buffer_.data(), size_};
  }

  [[nodiscard]] const char *CString() const { return buffer_.data(); }

private:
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
  out.Hex(AddressValue(address));
  Symbol(address, out);
}

void Describe(const EXCEPTION_POINTERS &info, Report &out) {
  const EXCEPTION_RECORD &record = *info.ExceptionRecord;
  out.Text("gpu-fault: code=");
  out.Hex(record.ExceptionCode, kCodeDigits);
  out.Text(" ");
  Frame(record.ExceptionAddress, out);
  out.Text("\n");
  const CONTEXT &context = *info.ContextRecord;
#ifdef _M_ARM64
  const std::array<std::pair<std::string_view, std::uint64_t>, 2> registers{{
      {"pc", context.Pc},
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

struct GuardState {
  std::mutex lock;
  std::atomic<DWORD> thread_id{0};
  std::atomic<LPTOP_LEVEL_EXCEPTION_FILTER> previous{nullptr};
};

GuardState &Guard() {
  static GuardState state;
  return state;
}

struct GuardedCall {
  void (*func)(void *);
  void *ctx;
};

DWORD WINAPI RunGuarded(LPVOID param) {
  const GuardedCall &call = *static_cast<const GuardedCall *>(param);
  call.func(call.ctx);
  return 0;
}

LONG WINAPI OnUnhandled(EXCEPTION_POINTERS *info) {
  const GuardState &guard = Guard();
  if (GetCurrentThreadId() == guard.thread_id) {
    ExitThread(info->ExceptionRecord->ExceptionCode);
  }
  const LPTOP_LEVEL_EXCEPTION_FILTER previous = guard.previous.load();
  if (previous != nullptr) {
    return previous(info);
  }
  return EXCEPTION_CONTINUE_SEARCH;
}

} // namespace

extern "C" void dx_gpu_install_fault_handler(void) {
  SymInitialize(GetCurrentProcess(), nullptr, TRUE);
  AddVectoredExceptionHandler(kFirstVectoredHandler, &OnFault);
}

extern "C" unsigned long dx_gpu_guarded(void (*func)(void *), void *ctx) {
  GuardedCall call{.func = func, .ctx = ctx};
  GuardState &guard = Guard();
  const std::scoped_lock hold(guard.lock);
  DWORD thread_id = 0;
  HANDLE thread = CreateThread(nullptr, 0, &RunGuarded, &call, CREATE_SUSPENDED,
                               &thread_id);
  if (thread == nullptr) {
    func(ctx);
    return 0;
  }
  guard.thread_id = thread_id;
  guard.previous = SetUnhandledExceptionFilter(&OnUnhandled);
  ResumeThread(thread);
  WaitForSingleObject(thread, INFINITE);
  SetUnhandledExceptionFilter(guard.previous.load());
  guard.thread_id = 0;
  guard.previous = nullptr;
  DWORD code = 0;
  if (GetExitCodeThread(thread, &code) == FALSE) {
    code = 0;
  }
  CloseHandle(thread);
  return code;
}

#else

extern "C" void dx_gpu_install_fault_handler(void) {}

extern "C" unsigned long dx_gpu_guarded(void (*func)(void *), void *ctx) {
  func(ctx);
  return 0;
}

#endif
