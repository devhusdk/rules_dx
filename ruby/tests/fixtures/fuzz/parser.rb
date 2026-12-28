# frozen_string_literal: true

module Parser
  def self.parse(data)
    if data.getbyte(0) == 70
      if data.getbyte(1) == 85
        raise "planted" if data.getbyte(2) == 90
      end
    end
    data.bytesize
  end
end
