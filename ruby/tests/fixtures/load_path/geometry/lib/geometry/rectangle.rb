# frozen_string_literal: true

require "units"

module Geometry
  Rectangle =
    Struct.new(:width, :height) do
      def area
        "#{width * height} #{Units::SQUARE}"
      end
    end
end
