# frozen_string_literal: true

require "coverage"

module RulesDxCoveragePaths
  def self.moves
    @moves ||= {}
  end

  def self.moved(from, to)
    moves["#{File.realpath(from)}/"] = "#{to}/"
  end

  def self.original(file)
    from, to = moves.find { |prefix, _| file.start_with?(prefix) }
    from ? to + file.delete_prefix(from) : file
  end

  def result(...)
    super.transform_keys { |file| RulesDxRunfilesPaths.runfile(RulesDxCoveragePaths.original(file)) }
  end
end

Coverage.singleton_class.prepend(RulesDxCoveragePaths)
