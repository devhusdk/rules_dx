# frozen_string_literal: true

Gem::Specification.new do |spec|
  spec.name = "configure_probe"
  spec.version = "1.0.0"
  spec.summary = "Builds a bundled library with a configure script and a Makefile"
  spec.authors = ["rules_dx"]
  spec.files = Dir["ext/configure_probe/**/*"].select { |file| File.file?(file) }
  spec.extensions = ["ext/configure_probe/extconf.rb"]
  spec.metadata["rubygems_mfa_required"] = "true"
end
