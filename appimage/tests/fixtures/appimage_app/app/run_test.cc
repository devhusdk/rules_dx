#include <cstddef>
#include <cstdlib>
#include <exception>
#include <filesystem>
#include <fstream>
#include <ios>
#include <iostream>
#include <iterator>
#include <map>
#include <memory>
#include <string>
#include <utility>
#include <vector>

#include <fcntl.h>
#include <spawn.h>
#include <sys/types.h>
#include <sys/utsname.h>
#include <sys/wait.h>
#include <unistd.h>

#include "rules_cc/cc/runfiles/runfiles.h"

namespace fs = std::filesystem;

namespace {

class Failure : public std::exception {
public:
  explicit Failure(std::string message) : text_(std::move(message)) {}
  [[nodiscard]] const char *what() const noexcept override {
    return text_.c_str();
  }

private:
  std::string text_;
};

[[noreturn]] void fail(const std::string &message) {
  throw Failure("FAIL: " + message);
}

std::string slurp(const fs::path &path) {
  std::ifstream in(path, std::ios::binary);
  return std::string((std::istreambuf_iterator<char>(in)),
                     std::istreambuf_iterator<char>());
}

std::string trimmed(std::string text) {
  while (!text.empty() && (text.back() == '\n' || text.back() == '\r')) {
    text.pop_back();
  }
  return text;
}

struct Result {
  int code;
  std::string out;
};

Result run_clean(const fs::path &exe, const std::vector<std::string> &args,
                 const fs::path &tmp, const std::vector<std::string> &env_in) {
  std::vector<std::string> words = {exe.string()};
  words.insert(words.end(), args.begin(), args.end());
  std::vector<char *> argv;
  argv.reserve(words.size() + 1);
  for (std::string &word : words) {
    argv.push_back(word.data());
  }
  argv.push_back(nullptr);
  std::vector<std::string> env_words = env_in;
  std::vector<char *> envp;
  envp.reserve(env_words.size() + 1);
  for (std::string &word : env_words) {
    envp.push_back(word.data());
  }
  envp.push_back(nullptr);
  const std::string out_path = (tmp / "stdout.txt").string();
  posix_spawn_file_actions_t actions;
  if (posix_spawn_file_actions_init(&actions) != 0) {
    fail("cannot prepare spawn");
  }
  constexpr mode_t kMode = 0600;
  const int flags = O_WRONLY | O_CREAT | O_TRUNC;
  int code = -1;
  pid_t pid = 0;
  if (posix_spawn_file_actions_addopen(&actions, STDOUT_FILENO,
                                       out_path.c_str(), flags, kMode) == 0 &&
      posix_spawnp(&pid, exe.c_str(), &actions, nullptr, argv.data(),
                   envp.data()) == 0) {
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
  return {code, trimmed(slurp(out_path))};
}

std::string quoted_after(const std::string &line, std::size_t from,
                         std::size_t *end) {
  const std::size_t open = line.find('"', from);
  if (open == std::string::npos) {
    return {};
  }
  const std::size_t close = line.find('"', open + 1);
  if (close == std::string::npos) {
    return {};
  }
  *end = close + 1;
  return line.substr(open + 1, close - open - 1);
}

struct Identity {
  std::map<std::string, std::string> files;
  std::map<std::string, std::string> fields;
};

Identity parse_identity(const fs::path &path) {
  std::ifstream in(path);
  Identity identity;
  bool in_files = false;
  std::string line;
  while (std::getline(in, line)) {
    if (line == "  \"files\": {") {
      in_files = true;
      continue;
    }
    if (in_files && line.rfind("  }", 0) == 0) {
      in_files = false;
      continue;
    }
    std::size_t end = 0;
    const std::string key = quoted_after(line, 0, &end);
    const std::string value = quoted_after(line, end, &end);
    if (key.empty() || value.empty()) {
      continue;
    }
    if (in_files && line.rfind("    \"", 0) == 0) {
      identity.files[key] = value;
    } else if (!in_files && line.rfind("  \"", 0) == 0) {
      identity.fields[key] = value;
    }
  }
  return identity;
}

std::string sha256_hex(const fs::path &file, const fs::path &tmp,
                       const std::string &path_env) {
  const Result ran = run_clean("sha256sum", {file.string()}, tmp, {path_env});
  if (ran.code != 0) {
    fail("sha256sum exited " + std::to_string(ran.code) + " for " +
         file.string());
  }
  return ran.out.substr(0, ran.out.find(' '));
}

void expect_field(const Identity &identity, const std::string &name,
                  const std::string &want) {
  const auto found = identity.fields.find(name);
  const std::string actual =
      found == identity.fields.end() ? "" : found->second;
  if (actual != want) {
    fail(name + " is " + actual + ", want " + want);
  }
}

bool ends_with(const std::string &text, const std::string &suffix) {
  return text.size() >= suffix.size() &&
         text.compare(text.size() - suffix.size(), suffix.size(), suffix) == 0;
}

struct Unpacked {
  fs::path identity_path;
  fs::path root;
  fs::path image;
  fs::path tmp;
};

void check_identity(const Unpacked &unpacked, const std::string &path_env) {
  const auto &[identity_path, root, image, tmp] = unpacked;
  const Identity identity = parse_identity(identity_path);
  if (identity.files.empty()) {
    fail("identity lists no files");
  }
  for (const auto &[path, hash] : identity.files) {
    if (!fs::is_regular_file(root / path)) {
      fail("identity names " + path + ", not in the image");
    }
    const std::string got = sha256_hex(root / path, tmp, path_env);
    if (got != hash) {
      std::string message = path;
      message.append(" is ")
          .append(got)
          .append(", identity says ")
          .append(hash);
      fail(message);
    }
  }
  if (identity.files.count("usr/lib/libgreet_shared.so") == 0) {
    fail("identity lacks usr/lib/libgreet_shared.so");
  }
  if (identity.files.count("usr/share/dxappimage/greeting.txt") == 0) {
    fail("identity lacks the resource");
  }

  utsname host{};
  if (uname(&host) != 0) {
    fail("uname failed");
  }
  expect_field(identity, "image_sha256", sha256_hex(image, tmp, path_env));
  expect_field(identity, "arch",
               std::string(static_cast<const char *>(host.machine)));
  expect_field(identity, "name", "dxappimage");
  expect_field(identity, "version", "1.2.3");
}

int run_test(const std::vector<std::string> &args) {
  std::string image_key;
  std::string identity_key;
  std::string expected;
  for (const std::string &arg : args) {
    if (ends_with(arg, ".AppImage.identity.json")) {
      identity_key = arg;
    } else if (ends_with(arg, ".AppImage")) {
      image_key = arg;
    } else {
      expected = arg;
    }
  }
  if (image_key.empty()) {
    fail("no .AppImage argument");
  }
  if (identity_key.empty()) {
    fail("no identity.json argument");
  }
  if (expected.empty()) {
    fail("no expected probe argument");
  }
  std::string error;
  const std::unique_ptr<rules_cc::cc::runfiles::Runfiles> runfiles(
      rules_cc::cc::runfiles::Runfiles::CreateForTest(&error));
  if (runfiles == nullptr) {
    fail("runfiles: " + error);
  }
  const char *tmp_env = std::getenv("TEST_TMPDIR");
  if (tmp_env == nullptr) {
    fail("missing TEST_TMPDIR");
  }
  const fs::path tmp = fs::absolute(tmp_env);
  const fs::path image = fs::absolute(runfiles->Rlocation(image_key));
  const fs::path identity_path =
      fs::absolute(runfiles->Rlocation(identity_key));

  const fs::path work = tmp / "relocated";
  fs::create_directories(work);
  const fs::path relocated = work / "dxappimage.AppImage";
  fs::copy_file(image, relocated, fs::copy_options::overwrite_existing);
  fs::permissions(relocated, fs::perms::owner_all | fs::perms::group_read |
                                 fs::perms::group_exec |
                                 fs::perms::others_read |
                                 fs::perms::others_exec);

  const std::string want = "resource=hello from the packaged resource\n"
                           "library=greeting from libgreet_shared.so\n"
                           "probe=" +
                           expected;
  const char *path_raw = std::getenv("PATH");
  const std::string path_env =
      std::string("PATH=") + (path_raw == nullptr ? "" : path_raw);
  const std::string tmpdir_env = "TMPDIR=" + tmp.string();
  const Result ran =
      run_clean(relocated, {}, tmp, {tmpdir_env, "APPIMAGE_EXTRACT_AND_RUN=1"});
  if (ran.code != 0) {
    fail("run exited " + std::to_string(ran.code));
  }
  if (ran.out != want) {
    fail("run printed '" + ran.out + "', want '" + want + "'");
  }

  const fs::path extract = tmp / "extract";
  fs::create_directories(extract);
  if (chdir(extract.c_str()) != 0) {
    fail("cannot enter " + extract.string());
  }
  const Result extracted =
      run_clean(relocated, {"--appimage-extract"}, tmp, {tmpdir_env});
  if (extracted.code != 0) {
    fail("--appimage-extract exited " + std::to_string(extracted.code));
  }
  const fs::path root = extract / "squashfs-root";
  if (!fs::is_directory(root)) {
    fail("--appimage-extract made no squashfs-root");
  }

  check_identity({identity_path, root, relocated, tmp}, path_env);
  return 0;
}

} // namespace

int main(int argc, const char *const *argv) {
  try {
    return run_test(std::vector<std::string>(argv + 1, argv + argc));
  } catch (const std::exception &error) {
    std::cerr << error.what() << '\n';
    return 1;
  }
}
