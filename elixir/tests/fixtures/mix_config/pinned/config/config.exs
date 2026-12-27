import Config

config :pinned, :flavor, Atom.to_string(config_env())
