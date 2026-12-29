# frozen_string_literal: true

Gem::Specification.new do |spec|
  spec.name = "native_probe"
  spec.version = "1.0.0"
  spec.summary = "Reports the compiler of its extension"
  spec.authors = ["rules_dx"]
  spec.files = ["ext/native_probe/extconf.rb", "ext/native_probe/native_probe.cc"]
  spec.extensions = ["ext/native_probe/extconf.rb"]
  spec.metadata["rubygems_mfa_required"] = "true"
end
