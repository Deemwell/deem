import sys
import calendar
from datetime import date

for line in sys.stdin:
    s = line.strip()
    y, m, d = map(int, s.split("-"))
    print(s, date(y, m, d).strftime("%A"), calendar.monthrange(y, m)[1], "leap" if calendar.isleap(y) else "common")
