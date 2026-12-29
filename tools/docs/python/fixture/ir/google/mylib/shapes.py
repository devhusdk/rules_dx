"""Circle module."""


class Circle:
    """A circle."""

    @staticmethod
    def unit() -> "Circle":
        """The unit circle."""
        return Circle()

    @classmethod
    async def load(
        cls, path: str, /, *names: str, strict: bool = False, **extra: int
    ) -> "Circle":
        """Load one."""
        return cls()


def helper():
    pass
