# frozen_string_literal: true

require "shared"

found = Shared::FROM
wanted = ENV.fetch("WANTED")
raise "found the file of #{found}, not of #{wanted}" unless found == wanted
