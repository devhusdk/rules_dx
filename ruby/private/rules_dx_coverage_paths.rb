# frozen_string_literal: true

require "coverage"

module RulesDxCoveragePaths
  def self.runfiles_paths(root, manifest)
    return {} unless File.file?(manifest)

    File.readlines(manifest, chomp: true).each_with_object({}) do |entry, paths|
      path = File.join(root, entry)
      next unless File.file?(path)

      real = File.realpath(path)
      paths[real] = path unless real == path
    end
  end

  PATHS = runfiles_paths(Dir.pwd, ENV.fetch("COVERAGE_MANIFEST", "")).freeze

  def result(*args, **kwargs)
    super.transform_keys { |file| PATHS.fetch(file, file) }
  end
end

Coverage.singleton_class.prepend(RulesDxCoveragePaths)
