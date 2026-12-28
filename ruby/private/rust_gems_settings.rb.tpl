# frozen_string_literal: true

require "digest"
require "fileutils"
require "json"
require "rubygems/package"
require "shellwords"
require "zlib"

settings = {settings}
root = __FILE__.delete_suffix(settings.fetch("path"))
home = File.join(root, "dx_cargo")

unless ENV["DX_CARGO_HOME"] == home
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

  script = lambda do |path, body|
    File.write(path, "#!/bin/sh\n#{body}\n")
    File.chmod(0o755, path)
  end
  script.(File.join(compilers, "cc"), 'eval exec "$DX_CC" \'"$@"\'')
  script.(File.join(compilers, "cxx"), 'eval exec "$DX_CXX" \'"$@"\'')
  script.(File.join(compilers, "linker"), 'eval exec "$DX_CC" "$LDFLAGS" \'"$@"\' "$LIBS"')
  script.(File.join(bin, "rustc"), <<~SH)
    exec #{File.join(root, settings.fetch("rustc")).shellescape} --sysroot=#{File.join(root, settings.fetch("sysroot")).shellescape} "$@" ${DX_LINKER:+-C "linker=$DX_LINKER"}
  SH
  script.(File.join(bin, "cargo"), <<~SH)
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
    export RUSTFLAGS="$RUSTFLAGS --remap-path-prefix=#{root.chomp("/")}=/proc/self/cwd --remap-path-prefix=#{home}=/cargo"
    exec #{File.join(root, settings.fetch("cargo")).shellescape} "$@"
  SH

  ENV["DX_CARGO_HOME"] = home
  ENV["CARGO_HOME"] = home
  ENV["CARGO"] = File.join(bin, "cargo")
  ENV["RUSTC"] = File.join(bin, "rustc")
  ENV["RUBY"] = RbConfig.ruby
  ENV["LIBCLANG_PATH"] = File.join(root, settings.fetch("libclang"))
  ENV["RB_SYS_CARGO_TARGET_DIR"] = File.join(home, "target")
  ENV["RB_SYS_FORCE_INSTALL_RUST_TOOLCHAIN"] = "false"
  ENV["PATH"] = [bin, ENV["PATH"]].join(File::PATH_SEPARATOR)
end
