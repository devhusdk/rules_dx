#include <sys/socket.h>
#include <sys/types.h>
#include <sys/wait.h>
#include <unistd.h>

#include <array>
#include <cstddef>
#include <string>
#include <thread>

namespace {
constexpr int kIncrements = 1000;
constexpr std::size_t kBufferSize = 512;

int race() {
  int counter = 0;
  const auto increment = [&counter] {
    for (int i = 0; i < kIncrements; ++i) {
      ++counter;
    }
  };
  std::thread first(increment);
  std::thread second(increment);
  first.join();
  second.join();
  return counter < 0 ? 1 : 0;
}

std::string read_all(int descriptor) {
  std::string output;
  std::array<char, kBufferSize> buffer{};
  ssize_t count = read(descriptor, buffer.data(), buffer.size());
  while (count > 0) {
    output.append(buffer.data(), static_cast<std::size_t>(count));
    count = read(descriptor, buffer.data(), buffer.size());
  }
  return output;
}

int run() {
  std::array<int, 2> ends{};
  if (socketpair(AF_UNIX, SOCK_STREAM, 0, ends.data()) != 0) {
    return 2;
  }
  const auto [reader, writer] = ends;
  const pid_t child = fork();
  if (child < 0) {
    return 2;
  }
  if (child == 0) {
    return dup2(writer, STDERR_FILENO) < 0 ? 2 : race();
  }
  close(writer);
  const std::string output = read_all(reader);
  int status = 0;
  if (waitpid(child, &status, 0) != child) {
    return 2;
  }
  const bool reported =
      output.find("ThreadSanitizer: data race") != std::string::npos;
  return reported && status != 0 ? 0 : 1;
}
} // namespace

int main() {
  try {
    return run();
  } catch (...) {
    return 2;
  }
}
