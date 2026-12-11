import sys
from fractions import Fraction
from math import prod

f = [Fraction(*map(int, line.split("/"))) for line in sys.stdin]
print(sum(f), prod(f))
