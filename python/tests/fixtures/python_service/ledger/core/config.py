# Copyright 2026 devhusdk
"""Configuration with file and environment overrides."""

import json
import os
from collections.abc import Mapping
from dataclasses import dataclass
from pathlib import Path

CONFIG_ENV = "LEDGER_CONFIG"


class ConfigError(ValueError):
    """Raised when a config file has invalid content."""


@dataclass(frozen=True)
class Config:
    """Ledger settings."""

    currency: str = "USD"
    tax_percent: int = 0
    items_path: str | None = None


def load_config(
    path: str | None = None, environ: Mapping[str, str] | None = None
) -> Config:
    """Load the config from path, the environment or the defaults."""
    environ = os.environ if environ is None else environ
    if path is None or path == "":
        path = environ.get(CONFIG_ENV)
    if path is None or path == "":
        return Config()
    raw = json.loads(Path(path).read_text(encoding="utf-8"))
    if not isinstance(raw, dict):
        msg = "config must be a JSON object"
        raise ConfigError(msg)
    unknown = sorted(set(raw) - {"currency", "tax_percent", "items_path"})
    if unknown:
        msg = f"unknown config keys: {', '.join(unknown)}"
        raise ConfigError(msg)
    config = Config(**raw)
    if not isinstance(config.currency, str):
        msg = "currency must be a string"
        raise ConfigError(msg)
    if isinstance(config.tax_percent, bool) or not isinstance(config.tax_percent, int):
        msg = "tax_percent must be an integer"
        raise ConfigError(msg)
    if config.tax_percent < 0:
        msg = "tax_percent must not be negative"
        raise ConfigError(msg)
    if config.items_path is not None and not isinstance(config.items_path, str):
        msg = "items_path must be a string"
        raise ConfigError(msg)
    return config
