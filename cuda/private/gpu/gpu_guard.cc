#include "cuda/private/gpu/gpu_guard.h"

#ifdef _WIN32
#include <windows.h>

#include <basetsd.h>
#include <dbghelp.h>
#include <errhandlingapi.h>
#include <excpt.h>
#include <fileapi.h>
#include <handleapi.h>
#include <heapapi.h>
#include <libloaderapi.h>
#include <minwinbase.h>
#include <minwindef.h>
#include <namedpipeapi.h>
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
#include <iterator>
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
constexpr std::string_view kProbeFlag = "--dx-gpu-probe=";
constexpr std::size_t kReadChunk = 4096;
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

LONG CALLBACK OnFault(EXCEPTION_POINTERS *info) noexcept {
  try {
    if (info->ExceptionRecord->ExceptionCode == EXCEPTION_ACCESS_VIOLATION) {
      static Report report;
      report = Report{};
      Describe(*info, report);
      WriteReport(report.View());
    }
  } catch (...) {
    return EXCEPTION_CONTINUE_SEARCH;
  }
  return EXCEPTION_CONTINUE_SEARCH;
}

unsigned long LastErrorCode() {
  return static_cast<unsigned long>(HRESULT_FROM_WIN32(GetLastError()));
}

class OwnedHandle {
public:
  OwnedHandle() = default;
  explicit OwnedHandle(HANDLE handle) : handle_(handle) {}
  OwnedHandle(const OwnedHandle &) = delete;
  OwnedHandle &operator=(const OwnedHandle &) = delete;
  OwnedHandle(OwnedHandle &&) = delete;
  OwnedHandle &operator=(OwnedHandle &&) = delete;
  ~OwnedHandle() { Reset(); }

  [[nodiscard]] HANDLE Get() const { return handle_; }
  HANDLE *Out() { return &handle_; }

  void Reset() {
    if (handle_ != nullptr) {
      CloseHandle(handle_);
      handle_ = nullptr;
    }
  }

private:
  HANDLE handle_ = nullptr;
};

class AttributeList {
public:
  explicit AttributeList(DWORD count) {
    SIZE_T size = 0;
    InitializeProcThreadAttributeList(nullptr, count, 0, &size);
    void *memory = HeapAlloc(GetProcessHeap(), 0, size);
    if (memory == nullptr) {
      error_ = static_cast<unsigned long>(E_OUTOFMEMORY);
      return;
    }
    list_ = static_cast<LPPROC_THREAD_ATTRIBUTE_LIST>(memory);
    if (InitializeProcThreadAttributeList(list_, count, 0, &size) == FALSE) {
      error_ = LastErrorCode();
      HeapFree(GetProcessHeap(), 0, list_);
      list_ = nullptr;
    }
  }
  AttributeList(const AttributeList &) = delete;
  AttributeList &operator=(const AttributeList &) = delete;
  AttributeList(AttributeList &&) = delete;
  AttributeList &operator=(AttributeList &&) = delete;
  ~AttributeList() {
    if (list_ != nullptr) {
      DeleteProcThreadAttributeList(list_);
      HeapFree(GetProcessHeap(), 0, list_);
    }
  }

  [[nodiscard]] LPPROC_THREAD_ATTRIBUTE_LIST Get() const { return list_; }
  [[nodiscard]] unsigned long Error() const { return error_; }

private:
  LPPROC_THREAD_ATTRIBUTE_LIST list_ = nullptr;
  unsigned long error_ = 0;
};

HANDLE InheritableCopy(HANDLE handle) {
  if (handle == nullptr || handle == INVALID_HANDLE_VALUE) {
    return nullptr;
  }
  HANDLE copy = nullptr;
  if (DuplicateHandle(GetCurrentProcess(), handle, GetCurrentProcess(), &copy,
                      0, TRUE, DUPLICATE_SAME_ACCESS) == FALSE) {
    return nullptr;
  }
  return copy;
}

HANDLE HandleFromValue(std::uint64_t value) {
  const auto address = static_cast<std::uintptr_t>(value);
  HANDLE handle = nullptr;
  std::memcpy(static_cast<void *>(&handle), &address, sizeof(handle));
  return handle;
}

std::wstring ProbeCommand(std::wstring_view exe, HANDLE pipe,
                          unsigned selector) {
  std::string flag(kProbeFlag);
  std::array<char, sizeof(std::uint64_t) * 2> digits{};
  const auto handle_digits =
      std::to_chars(digits.data(), digits.data() + digits.size(),
                    AddressValue(pipe), kHexBase);
  flag.append(digits.data(), handle_digits.ptr);
  flag += ',';
  const auto selector_digits =
      std::to_chars(digits.data(), digits.data() + digits.size(), selector);
  flag.append(digits.data(), selector_digits.ptr);
  std::wstring command = L"\"";
  command.append(exe);
  command += L"\" ";
  for (const char c : flag) {
    command += static_cast<wchar_t>(c);
  }
  return command;
}

bool ParseProbeFlag(int argc, char **argv, HANDLE &pipe, unsigned &selector) {
  const std::vector<std::string_view> args(argv, std::next(argv, argc));
  for (const std::string_view arg : args) {
    if (arg.substr(0, kProbeFlag.size()) != kProbeFlag) {
      continue;
    }
    const char *const end = arg.data() + arg.size();
    std::uint64_t value = 0;
    const auto handle_end =
        std::from_chars(arg.data() + kProbeFlag.size(), end, value, kHexBase);
    if (handle_end.ec != std::errc{} || handle_end.ptr == end ||
        *handle_end.ptr != ',') {
      return false;
    }
    const auto selector_end =
        std::from_chars(handle_end.ptr + 1, end, selector);
    if (selector_end.ec != std::errc{} || selector_end.ptr != end) {
      return false;
    }
    pipe = HandleFromValue(value);
    return true;
  }
  return false;
}

void ReadAll(HANDLE pipe, std::vector<unsigned char> &bytes) {
  std::array<unsigned char, kReadChunk> chunk{};
  DWORD got = 0;
  while (ReadFile(pipe, chunk.data(), static_cast<DWORD>(chunk.size()), &got,
                  nullptr) != FALSE &&
         got != 0) {
    bytes.insert(bytes.end(), chunk.begin(), std::next(chunk.begin(), got));
  }
}

unsigned long SpawnProbe(unsigned selector, std::vector<unsigned char> &bytes) {
  std::vector<wchar_t> exe(kLongPathChars);
  const DWORD exe_length =
      GetModuleFileNameW(nullptr, exe.data(), static_cast<DWORD>(exe.size()));
  if (exe_length == 0 || exe_length >= exe.size()) {
    return LastErrorCode();
  }
  OwnedHandle read_end;
  OwnedHandle write_end;
  if (CreatePipe(read_end.Out(), write_end.Out(), nullptr, 0) == FALSE ||
      SetHandleInformation(write_end.Get(), HANDLE_FLAG_INHERIT,
                           HANDLE_FLAG_INHERIT) == FALSE) {
    return LastErrorCode();
  }
  // The child writes its fault report to stderr, so it gets an inheritable
  // copy of ours next to the pipe and nothing else.
  OwnedHandle error_out(InheritableCopy(GetStdHandle(STD_ERROR_HANDLE)));
  std::vector<HANDLE> inherited{write_end.Get()};
  if (error_out.Get() != nullptr) {
    inherited.push_back(error_out.Get());
  }
  const AttributeList attributes(1);
  if (attributes.Get() == nullptr) {
    return attributes.Error();
  }
  if (UpdateProcThreadAttribute(
          attributes.Get(), 0, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
          static_cast<void *>(inherited.data()),
          inherited.size() * sizeof(HANDLE), nullptr, nullptr) == FALSE) {
    return LastErrorCode();
  }
  STARTUPINFOEXW startup{};
  startup.StartupInfo.cb = sizeof(startup);
  startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
  startup.StartupInfo.hStdError = error_out.Get();
  startup.lpAttributeList = attributes.Get();
  std::wstring command =
      ProbeCommand({exe.data(), exe_length}, write_end.Get(), selector);
  PROCESS_INFORMATION child{};
  if (CreateProcessW(exe.data(), command.data(), nullptr, nullptr, TRUE,
                     EXTENDED_STARTUPINFO_PRESENT, nullptr, nullptr,
                     &startup.StartupInfo, &child) == FALSE) {
    return LastErrorCode();
  }
  const OwnedHandle process(child.hProcess);
  const OwnedHandle thread(child.hThread);
  // Dropping our write end lets ReadAll see end-of-file once the child exits.
  write_end.Reset();
  error_out.Reset();
  ReadAll(read_end.Get(), bytes);
  WaitForSingleObject(process.Get(), INFINITE);
  DWORD exit_code = 0;
  if (GetExitCodeProcess(process.Get(), &exit_code) == FALSE) {
    return LastErrorCode();
  }
  return exit_code;
}

} // namespace

extern "C" void dx_gpu_install_fault_handler(void) {
  SymInitialize(GetCurrentProcess(), nullptr, TRUE);
  AddVectoredExceptionHandler(kFirstVectoredHandler, &OnFault);
}

struct dx_gpu_probe_sink {
  HANDLE pipe;
};

extern "C" void dx_gpu_probe_write(const dx_gpu_probe_sink *sink,
                                   const void *record, size_t size) {
  WriteAll(sink->pipe, {static_cast<const char *>(record), size});
}

extern "C" int dx_gpu_probe_child(int argc, char **argv,
                                  dx_gpu_probe_fn probe) {
  dx_gpu_probe_sink sink{nullptr};
  unsigned selector = 0;
  if (!ParseProbeFlag(argc, argv, sink.pipe, selector)) {
    return 0;
  }
  // Anything the probe starts must not hold the pipe open past our exit.
  SetHandleInformation(sink.pipe, HANDLE_FLAG_INHERIT, 0);
  dx_gpu_install_fault_handler();
  // An unhandled fault must end the child with its NTSTATUS as exit code
  // rather than wait on an error dialog.
  SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX |
               SEM_NOOPENFILEERRORBOX);
  probe(&sink, selector);
  CloseHandle(sink.pipe);
  return 1;
}

extern "C" unsigned long dx_gpu_probe(unsigned selector,
                                      dx_gpu_probe_fn /*probe*/, void *record,
                                      size_t size) {
  std::vector<unsigned char> bytes;
  const unsigned long code = SpawnProbe(selector, bytes);
  const std::size_t complete = size == 0 ? 0 : bytes.size() / size;
  if (complete > 0) {
    std::memcpy(record, &bytes.at((complete - 1) * size), size);
  }
  return code;
}

#else

#include <cstring>

struct dx_gpu_probe_sink {
  void *record;
  size_t size;
};

extern "C" void dx_gpu_install_fault_handler(void) {}

extern "C" void dx_gpu_probe_write(const dx_gpu_probe_sink *sink,
                                   const void *record, size_t size) {
  if (size == sink->size) {
    std::memcpy(sink->record, record, size);
  }
}

extern "C" int dx_gpu_probe_child(int /*argc*/, char ** /*argv*/,
                                  dx_gpu_probe_fn /*probe*/) {
  return 0;
}

extern "C" unsigned long dx_gpu_probe(unsigned selector, dx_gpu_probe_fn probe,
                                      void *record, size_t size) {
  const dx_gpu_probe_sink sink{record, size};
  probe(&sink, selector);
  return 0;
}

#endif
