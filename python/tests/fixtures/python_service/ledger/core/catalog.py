# Copyright 2026 devhusdk
"""Item catalog and quotes."""

import json
from dataclasses import dataclass
from importlib import resources
from pathlib import Path

from ledger.core.config import Config


@dataclass(frozen=True)
class Item:
    """One catalog entry."""

    sku: str
    name: str
    price_cents: int


class UnknownSkuError(KeyError):
    """Raised when a SKU is not in the catalog."""


def read_items_bytes(config: Config) -> bytes:
    """Return the raw item data from the configured path or the package."""
    items_path = config.items_path
    if items_path is not None and items_path != "":
        return Path(items_path).read_bytes()
    return resources.files("ledger.core").joinpath("items.json").read_bytes()


class Catalog:
    """Items with prices, quoted under a config."""

    def __init__(self, config: Config | None = None) -> None:
        """Load the items selected by config."""
        self.config = config or Config()
        raw = json.loads(read_items_bytes(self.config))
        self._items = {entry["sku"]: Item(**entry) for entry in raw}

    def items(self) -> list[Item]:
        """Return all items sorted by SKU."""
        return sorted(self._items.values(), key=lambda item: item.sku)

    def get(self, sku: str) -> Item:
        """Return the item for sku."""
        try:
            return self._items[sku]
        except KeyError:
            raise UnknownSkuError(sku) from None

    def quote(self, sku: str, quantity: int) -> dict[str, str | int]:
        """Return the priced quote for quantity units of sku."""
        if quantity < 1:
            msg = "quantity must be at least 1"
            raise ValueError(msg)
        item = self.get(sku)
        net = item.price_cents * quantity
        tax = net * self.config.tax_percent // 100
        return {
            "sku": sku,
            "quantity": quantity,
            "currency": self.config.currency,
            "net_cents": net,
            "tax_cents": tax,
            "total_cents": net + tax,
        }
