# frozen_string_literal: true

require "rbconfig"

def features
  set = {}
  [RbConfig::CONFIG["rubylibdir"], RbConfig::CONFIG["rubyarchdir"]].compact.uniq.each do |dir|
    Dir.glob("**/*.{rb,so}", base: dir).each do |f|
      next if f.start_with?("#{RbConfig::CONFIG["arch"]}/")

      set[f.sub(/\.(rb|so)\z/, "")] = true
    end
  end
  $LOADED_FEATURES.each do |f|
    next if File.absolute_path?(f)

    set[f.sub(/\.(rb|so)\z/, "")] = true
  end
  set.keys.sort
end

def names(path)
  File.read(path).split("\n").reject(&:empty?)
end

want = features
have, windows_only, posix_only = ARGV.map { |path| names(path) }
have = have - posix_only + windows_only if Gem.win_platform?
missing = want - have
extra = have - want
exit 0 if missing.empty? && extra.empty?
warn "the generated stdlib.txt does not match Ruby #{RUBY_VERSION}"
missing.each { |f| warn "missing: #{f}" }
extra.each { |f| warn "extra: #{f}" }
if (out = ENV["TEST_UNDECLARED_OUTPUTS_DIR"])
  File.write(File.join(out, "stdlib.txt"), want.join("\n") + "\n")
end
exit 1
