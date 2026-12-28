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
    next if f.start_with?("/")

    set[f.sub(/\.(rb|so)\z/, "")] = true
  end
  set.keys.sort
end

want = features
have = File.read(ARGV[0]).split("\n").reject(&:empty?)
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
