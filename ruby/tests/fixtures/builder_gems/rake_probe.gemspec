# frozen_string_literal: true

Gem::Specification.new do |spec|
  spec.name = "rake_probe"
  spec.version = "1.0.0"
  spec.summary = "Has an extension that builds with rake"
  spec.authors = ["rules_dx"]
  spec.files = Dir["ext/rake_probe/**/*"].select { |file| File.file?(file) }
  spec.extensions = ["ext/rake_probe/Rakefile"]
  spec.add_dependency "rake", "= 13.2.1"
  spec.metadata["rubygems_mfa_required"] = "true"
end
