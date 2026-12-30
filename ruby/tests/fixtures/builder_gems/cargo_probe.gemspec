# frozen_string_literal: true

Gem::Specification.new do |spec|
  spec.name = "cargo_probe"
  spec.version = "1.0.0"
  spec.summary = "Has an extension that builds with cargo"
  spec.authors = ["rules_dx"]
  spec.files = Dir["ext/cargo_probe/**/*"].select { |file| File.file?(file) }
  spec.extensions = ["ext/cargo_probe/Cargo.toml"]
  spec.metadata["rubygems_mfa_required"] = "true"
end
