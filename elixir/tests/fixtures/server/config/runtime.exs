import Config

config :server, :answer,
  mark: System.fetch_env!("MARK"),
  env: to_string(config_env())
