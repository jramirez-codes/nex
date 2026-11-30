from .util import helper, MAX_DEPTH as LIMIT
from . import util


class Greeter:
    """Something that greets."""

    def greet(self) -> str:
        raise NotImplementedError


class Parser(Greeter):
    """Splits text into words."""

    def __init__(self, src: str):
        self.src = src

    def parse(self) -> list[str]:
        """Split into tokens.

        At most LIMIT of them.
        """
        limit = helper() + util.helper() + LIMIT
        return [self._next_token(w) for w in self.src.split()[:limit]]

    def _next_token(self, word: str) -> str:
        return word

    @property
    def size(self) -> int:
        return len(self.src)
