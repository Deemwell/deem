xs = range(2000000)
ev = [x for x in xs if x % 2 == 0]
sq = [x * x % 1000 for x in ev]
print(len(ev), sum(sq), max(sq), sq[12345])
