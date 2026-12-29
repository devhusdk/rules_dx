"""The shipped sqlfluff config states every rule sqlfluff has."""

import configparser
import os
from pathlib import Path

from sqlfluff import list_rules


def main() -> None:
    """A rule that is neither selected nor excluded is silently off."""
    config = configparser.ConfigParser()
    config.read(os.environ["SQLFLUFF_CONFIG"], encoding="utf-8")
    selected = set(config["sqlfluff"]["rules"].split(","))
    excluded = {
        line.split(":", 1)[0]
        for line in Path(os.environ["SQLFLUFF_EXCLUDED"])
        .read_text(encoding="utf-8")
        .splitlines()
    }
    known = {rule.code for rule in list_rules()}
    assert selected | excluded == known, sorted(known ^ (selected | excluded))


if __name__ == "__main__":
    main()
