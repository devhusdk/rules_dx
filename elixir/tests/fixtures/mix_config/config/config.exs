import Config

config :settings, :flavor, "base"

import_config "#{config_env()}.exs"
