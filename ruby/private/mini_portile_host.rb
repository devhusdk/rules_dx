# frozen_string_literal: true

# Upstream: held (flavorjones/mini_portile)
# Why: llvm-mingw calls its target aarch64-w64-windows-gnu, and the config.sub of a configure script only knows it as aarch64-w64-mingw32.
if RbConfig::CONFIG["host_os"].include?("mingw")
  class MiniPortile
    prepend(
      Module.new do
        def detect_host
          super&.sub(/-windows-gnu\z/, "-mingw32")
        end
      end
    )
  end
end
