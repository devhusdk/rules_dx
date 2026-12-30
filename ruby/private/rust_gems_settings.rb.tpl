# frozen_string_literal: true

require "digest"
require "fileutils"
require "json"
require "rubygems/package"
require "shellwords"
require "zlib"

settings = {settings}
root = __FILE__.delete_suffix(settings.fetch("path"))
home = File.join(root, "dx_cargo_#{Digest::SHA256.hexdigest(ENV.fetch("BUNDLE_PATH"))[0, 8]}")

unless ENV["DX_CARGO_HOME"] == home
  Thread.new do
    sleep 300
    $stderr.puts "EXP watchdog"
    $stderr.puts `C:/Windows/System32/WindowsPowerShell/v1.0/powershell.exe -NoProfile -Command "Get-CimInstance Win32_Process | Sort-Object ProcessId | ForEach-Object { 'EXP ' + $_.ProcessId + ' <- ' + $_.ParentProcessId + ' ' + $_.CreationDate + ' cpu ' + $_.UserModeTime + ' ' + $_.CommandLine }"`
    Thread.list.each { |thread| $stderr.puts "EXP thread", thread.backtrace }
    Dir.glob("#{root}/bazel-out/*/bin/ruby/tests/fixtures/builder_gems/vendor/**/{gem_make.out,mkmf.log}").each { |log| $stderr.puts "EXP log #{log}", File.read(log) }
    $stderr.flush
    system("C:/Windows/System32/taskkill.exe", "/F", "/T", "/PID", Process.pid.to_s)
  end if RbConfig::CONFIG["host_os"].include?("mingw")
  FileUtils.rm_rf(home)
  bin = File.join(home, "bin")
  compilers = File.join(home, "compilers")
  vendor = File.join(home, "vendor")
  FileUtils.mkdir_p([bin, compilers, vendor])

  settings.fetch("crates").each do |crate|
    path = File.join(root, crate)
    Zlib::GzipReader.open(path) do |gzip|
      Gem::Package::TarReader.new(gzip).each do |entry|
        next unless entry.file?

        target = File.expand_path(entry.full_name, vendor)
        raise "#{crate}: #{entry.full_name} leaves the crate" unless target.start_with?("#{vendor}/")

        FileUtils.mkdir_p(File.dirname(target))
        File.binwrite(target, entry.read.to_s)
      end
    end
    checksum = JSON.generate("files" => {}, "package" => Digest::SHA256.file(path).hexdigest)
    File.write(File.join(vendor, File.basename(crate, ".crate"), ".cargo-checksum.json"), checksum)
  end

  File.write(File.join(home, "config.toml"), <<~TOML)
    [source.crates-io]
    replace-with = "dx"

    [source.dx]
    directory = #{vendor.to_json}

    [net]
    offline = true
  TOML

  remap = "--remap-path-prefix=#{root.chomp("/")}=/proc/self/cwd --remap-path-prefix=#{home}=/cargo"
  mingw = settings.fetch("mingw", nil)

  if mingw
    sysroot = File.join(home, "sysroot")
    mingw.fetch("files").each do |source, relative|
      target = File.join(sysroot, relative)
      FileUtils.mkdir_p(File.dirname(target))
      FileUtils.cp(File.join(root, source), target)
    end
    triple = mingw.fetch("triple")
    cargo = File.join(sysroot, "bin", "cargo.exe")
    rustc = File.join(sysroot, "bin", "rustc.exe")
    ENV["CARGO_BUILD_TARGET"] = triple
    ENV["CARGO_TARGET_#{triple.upcase.tr("-", "_")}_LINKER"] = RbConfig::CONFIG["CC"]
    ENV["RUSTFLAGS"] = [ENV["RUSTFLAGS"], remap].compact.join(" ")
    ENV["BINDGEN_EXTRA_CLANG_ARGS"] = "--target=#{triple} -resource-dir \"#{sysroot}\""
  else
    rustc = File.join(root, settings.fetch("rustc"))
    cargo = File.join(root, settings.fetch("cargo"))
    script = lambda do |path, body|
      File.write(path, "#!/bin/sh\n#{body}\n")
      File.chmod(0o755, path)
    end
    cargo_wrapper = File.join(bin, "cargo")
    rustc_wrapper = File.join(bin, "rustc")
    script.(File.join(compilers, "cc"), 'eval exec "$DX_CC" \'"$@"\'')
    script.(File.join(compilers, "cxx"), 'eval exec "$DX_CXX" \'"$@"\'')
    script.(File.join(compilers, "linker"), 'eval exec "$DX_CC" "$LDFLAGS" \'"$@"\' "$LIBS"')
    compile = lambda do |sysroot|
      "exec #{rustc.shellescape} --sysroot=#{File.join(root, sysroot).shellescape} \"$@\""
    end
    target_compile = "#{compile.(settings.fetch("sysroot"))} ${DX_LINKER:+-C \"linker=$DX_LINKER\"}"
    host = settings.fetch("host", nil)

    if host
      values = File.foreach(File.join(root, host.fetch("cc")), chomp: true).map do |line|
        name, value = line.split("\t", 2)
        value = value.gsub(/@root(\d+)@/) { host.fetch("roots").fetch(Regexp.last_match(1).to_i) }
        [name, value.gsub("@execroot@/", root)]
      end
      grouped = values.group_by(&:first).transform_values { |pairs| pairs.map(&:last) }
      exports = grouped.fetch("ENV", []).map { |pair| "export #{pair.shellescape}\n" }.join
      host_tool = lambda do |name, tool, flags, libraries|
        path = File.join(compilers, name)
        script.(path, "#{exports}exec #{[tool, *flags].shelljoin} \"$@\" #{libraries.shelljoin}")
        path
      end
      cc_tool, *cc_flags = grouped.fetch("CC")
      cxx_tool, *cxx_flags = grouped.fetch("CXX")
      ENV["HOST_CC"] = host_tool.("host-cc", cc_tool, cc_flags, [])
      ENV["HOST_CXX"] = host_tool.("host-cxx", cxx_tool, cxx_flags, [])
      linker = host_tool.("host-linker", cc_tool, grouped.fetch("LDFLAGS", []), grouped.fetch("LIBS", []))
      script.(rustc_wrapper, <<~SH)
        case " $* " in
          *" --target "*) #{target_compile} ;;
        esac
        #{compile.(host.fetch("sysroot"))} -C #{"linker=#{linker}".shellescape}
      SH
      ENV["CARGO_BUILD_TARGET"] = settings.fetch("target")
    else
      script.(rustc_wrapper, target_compile)
    end
    script.(cargo_wrapper, <<~SH)
      clang_args=
      if [ -n "$CC" ]; then
        export DX_CC="$CC" DX_CXX="$CXX"
        clang_args="$CC "
        clang_args="${clang_args#* }"
        expand() {
          while :; do
            case "$clang_args" in
              *"$1"*) clang_args="${clang_args%%"$1"*}$2${clang_args#*"$1"}" ;;
              *) break ;;
            esac
          done
        }
        expand __BAZEL_XCODE_DEVELOPER_DIR__ "$DEVELOPER_DIR"
        expand __BAZEL_XCODE_SDKROOT__ "$SDKROOT"
        export CC=#{File.join(compilers, "cc").shellescape} CXX=#{File.join(compilers, "cxx").shellescape}
        export DX_LINKER=#{File.join(compilers, "linker").shellescape}
      fi
      export BINDGEN_EXTRA_CLANG_ARGS="--target=#{settings.fetch("target")} $clang_args"
      export RUSTFLAGS="$RUSTFLAGS #{remap}"
      exec #{cargo.shellescape} "$@"
    SH
    cargo, rustc = cargo_wrapper, rustc_wrapper
  end

  ENV["DX_CARGO_HOME"] = home
  ENV["CARGO_HOME"] = home
  ENV["CARGO"] = cargo
  ENV["RUSTC"] = rustc
  ENV["RUBY"] = RbConfig.ruby
  ENV["LIBCLANG_PATH"] = File.join(root, settings.fetch("libclang"))
  ENV["RB_SYS_CARGO_TARGET_DIR"] = File.join(home, "target")
  ENV["RB_SYS_FORCE_INSTALL_RUST_TOOLCHAIN"] = "false"
  ENV["PATH"] = [bin, ENV["PATH"]].join(File::PATH_SEPARATOR)
end

target_rbconfig = ENV["RULES_RUBY_TARGET_RBCONFIG"]
extension = File.dirname($PROGRAM_NAME)

# Why: rb_sys writes its Makefile from the RbConfig of the Ruby that runs, not from --target-rbconfig.
if target_rbconfig && File.basename($PROGRAM_NAME) == "extconf.rb" && File.file?(File.join(extension, "Cargo.toml"))
  target = Module.new
  Kernel.load(target_rbconfig, target)
  RbConfig::CONFIG.replace(target::RbConfig::CONFIG.merge("srcdir" => extension, "CROSS_COMPILING" => "yes"))
  RbConfig::MAKEFILE_CONFIG.replace(target::RbConfig::MAKEFILE_CONFIG.merge("srcdir" => extension))
end
