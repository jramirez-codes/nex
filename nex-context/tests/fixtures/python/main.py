import os
import pkg.parser
from pkg.parser import Parser as P


def run(src: str) -> int:
    """Parse and count."""
    p = P(src)
    os.path.join("a", "b")
    q = pkg.parser.Parser(src)
    return len(p.parse()) + len(q.parse())
