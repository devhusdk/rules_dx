# frozen_string_literal: true

require "coverage"

module RulesDxCoveragePaths
  def result(...)
    super.transform_keys { |file| RulesDxRunfilesPaths.runfile(file) }
  end
end

Coverage.singleton_class.prepend(RulesDxCoveragePaths)
