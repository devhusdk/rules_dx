# frozen_string_literal: true

Gem::Specification.new do |spec|
  spec.name = "cmake_probe"
  spec.version = "1.0.0"
  spec.summary = "Has an extension that builds with cmake"
  spec.authors = ["rules_dx"]
  spec.files = Dir["ext/cmake_probe/**/*"].select { |file| File.file?(file) }
  spec.extensions = ["ext/cmake_probe/CMakeLists.txt"]
  spec.metadata["rubygems_mfa_required"] = "true"
end
