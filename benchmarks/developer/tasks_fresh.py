"""Benchmark C, "fresh" suite: 20 classic tasks of the long kind (15-50 lines of Python),
written after the library catalog (docs/LIBRARY_CATALOG.md) was frozen and never used while
designing the language or the library. Same rules as tasks_long.py: one line of standard
input, hidden tests."""

T = []


def task(id, statement, ref, inputs, perf=False, cat="fresh"):
    T.append({"id": id, "statement": statement, "ref": ref, "inputs": inputs, "perf": perf, "cat": cat, "split": "dev" if len(T) % 2 == 0 else "test"})


task("rle_codec", "The input is `enc TEXT` or `dec CODE`. Run-length encoding writes every run of equal characters as the character followed by the run length (`aaab` -> `a3b1`); TEXT has letters only. For enc print the code of TEXT, for dec print the text of CODE (counts may have several digits).",
     r'''
import re
op,s=input().split()
if op=="enc":
    out=[];i=0
    while i<len(s):
        j=i
        while j<len(s) and s[j]==s[i]: j+=1
        out.append(s[i]+str(j-i)); i=j
    print("".join(out))
else:
    print("".join(c*int(n) for c,n in re.findall(r"([A-Za-z])(\d+)",s)))
''', ["enc aaabccdddd", "dec a3b1c2d4", "enc z", "dec x12y1", "enc abAB"])

task("edit_distance", "The input is two words separated by a space. Print the Levenshtein distance between them (the fewest single-character insertions, deletions and substitutions turning the first into the second).",
     r'''
a,b=input().split()
p=list(range(len(b)+1))
for i,x in enumerate(a,1):
    c=[i]
    for j,y in enumerate(b,1):
        c.append(min(p[j]+1,c[j-1]+1,p[j-1]+(x!=y)))
    p=c
print(p[-1])
''', ["kitten sitting", "flaw lawn", "abc abc", "a bcdef", "intention execution"])

task("lis_len", "The input is integers separated by spaces. Print the length of the longest strictly increasing subsequence (not necessarily contiguous).",
     r'''
import bisect
a=list(map(int,input().split()))
t=[]
for x in a:
    i=bisect.bisect_left(t,x)
    if i==len(t): t.append(x)
    else: t[i]=x
print(len(t))
''', ["10 9 2 5 3 7 101 18", "0 1 0 3 2 3", "7 7 7 7", "5", "1 2 3 4 5 6 7 8 9 -1"])

task("coin_ways", "The input is `AMOUNT | C1 C2 ...` (coin values). Print the number of different ways to make AMOUNT from these coins, each usable any number of times; the order of coins does not matter.",
     r'''
a,c=input().split("|")
a=int(a);cs=list(map(int,c.split()))
w=[1]+[0]*a
for x in cs:
    for v in range(x,a+1): w[v]+=w[v-x]
print(w[a])
''', ["5 | 1 2 5", "3 | 2", "10 | 10", "0 | 1 2", "100 | 1 5 10 25 50"])

task("task_order", "The input is dependencies separated by commas, each `A>B` meaning task A must come before task B (task names are words). Print an order of all tasks that respects every dependency, separated by spaces; when several tasks are available, take the alphabetically smallest first. If no order exists, print cycle.",
     r'''
import heapq
deps=[d.split(">") for d in input().split(",")]
nodes=set();out={};ind={}
for a,b in deps:
    nodes|={a,b}
for n in nodes: out[n]=[];ind[n]=0
for a,b in deps:
    out[a].append(b);ind[b]+=1
h=[n for n in nodes if ind[n]==0];heapq.heapify(h);r=[]
while h:
    n=heapq.heappop(h);r.append(n)
    for m in out[n]:
        ind[m]-=1
        if ind[m]==0: heapq.heappush(h,m)
print(" ".join(r) if len(r)==len(nodes) else "cycle")
''', ["wake>wash,wash>dress,wake>eat,eat>leave,dress>leave", "a>b,b>c,c>a", "b>a", "x>y,x>z,z>y", "d>c,c>b,b>a,e>a"])

task("friend_groups", "The input is `N | U-V,U-V,...`: people 1..N and pairs of friends (the list after | may be empty). Friends of friends are in the same group. Print the number of groups and the size of the largest group, separated by a space.",
     r'''
n,e=input().split("|")
n=int(n);p=list(range(n+1))
def f(x):
    while p[x]!=x:
        p[x]=p[p[x]];x=p[x]
    return x
for s in e.strip().split(","):
    if s:
        a,b=map(int,s.split("-"));p[f(a)]=f(b)
from collections import Counter
c=Counter(f(i) for i in range(1,n+1))
print(len(c),max(c.values()))
''', ["5 | 1-2,2-3,4-5", "4 | ", "6 | 1-2,3-4,5-6,2-3,4-1", "1 | ", "7 | 1-7,2-6,3-5"])

task("spiral", "The input is a matrix: rows separated by `;`, numbers in a row by spaces. Print its elements in clockwise spiral order starting at the top-left corner, separated by spaces.",
     r'''
m=[r.split() for r in input().split(";")]
out=[]
while m:
    out+=m.pop(0)
    m=[list(r) for r in zip(*m)][::-1]
print(" ".join(out))
''', ["1 2 3;4 5 6;7 8 9", "1 2 3 4;5 6 7 8;9 10 11 12", "7", "1 2;3 4;5 6", "1;2;3"])

task("rotate_matrix", "The input is `K | MATRIX`: a count K and a matrix (rows separated by `;`, numbers by spaces). Rotate the matrix 90 degrees clockwise K times and print it in the same format.",
     r'''
k,m=input().split("|")
g=[r.split() for r in m.strip().split(";")]
for _ in range(int(k)%4):
    g=[list(r) for r in zip(*g[::-1])]
print(";".join(" ".join(r) for r in g))
''', ["1 | 1 2;3 4", "2 | 1 2 3;4 5 6", "4 | 1 2;3 4", "3 | 1 2 3", "5 | 1 2;3 4;5 6"])

task("rpn_eval", "The input is an expression in reverse Polish notation: integers and the operators + - * / separated by spaces (/ is integer division rounding down). Print its value.",
     r'''
st=[]
for t in input().split():
    if t in "+-*/":
        b=st.pop();a=st.pop()
        st.append(a+b if t=="+" else a-b if t=="-" else a*b if t=="*" else a//b)
    else: st.append(int(t))
print(st[-1])
''', ["3 4 + 2 *", "5 1 2 + 4 * + 3 -", "7 2 /", "-7 2 /", "42"])

task("day_of_week", "The input is a date `YYYY-MM-DD` (Gregorian calendar, year 1600..2400). Print its weekday as an English name (Monday ... Sunday).",
     r'''
import datetime
y,m,d=map(int,input().split("-"))
print(datetime.date(y,m,d).strftime("%A"))
''', ["2024-02-29", "2000-01-01", "1969-07-20", "2026-11-15", "1600-03-01", "2399-12-31"])

task("islands", "The input is a grid: rows of 0 and 1 separated by `;`. Islands are groups of 1-cells connected up, down, left or right. Print the number of islands and the area of the largest one (0 0 if there is no land).",
     r'''
g=[list(r) for r in input().split(";")]
h=len(g);w=len(g[0]);seen=set();sizes=[]
for i in range(h):
    for j in range(w):
        if g[i][j]=="1" and (i,j) not in seen:
            st=[(i,j)];seen.add((i,j));n=0
            while st:
                a,b=st.pop();n+=1
                for x,y in ((a+1,b),(a-1,b),(a,b+1),(a,b-1)):
                    if 0<=x<h and 0<=y<w and g[x][y]=="1" and (x,y) not in seen:
                        seen.add((x,y));st.append((x,y))
            sizes.append(n)
print(len(sizes),max(sizes) if sizes else 0)
''', ["1100;0100;0011", "000;000", "111;101;111", "1010;0101;1010", "1"])

task("ranges", "The input is a sorted list of distinct integers separated by commas. Print it with every run of consecutive integers of length at least 2 written as `A-B`, items separated by commas (`1,2,3,5,7,8` -> `1-3,5,7-8`).",
     r'''
a=list(map(int,input().split(",")))
out=[];i=0
while i<len(a):
    j=i
    while j+1<len(a) and a[j+1]==a[j]+1: j+=1
    out.append(str(a[i]) if i==j else f"{a[i]}-{a[j]}"); i=j+1
print(",".join(out))
''', ["1,2,3,5,7,8", "4", "1,3,5", "-3,-2,-1,0,1,10,11", "1,2"])

task("tictactoe", "The input is a tic-tac-toe board: three rows separated by `;`, each three characters X, O or . (empty). Print X or O if that player has three in a row (row, column or diagonal), draw if nobody has and the board is full, and none otherwise.",
     r'''
b="".join(input().split(";"))
L=[(0,1,2),(3,4,5),(6,7,8),(0,3,6),(1,4,7),(2,5,8),(0,4,8),(2,4,6)]
w=[b[i] for i,j,k in L if b[i]!="." and b[i]==b[j]==b[k]]
print(w[0] if w else "draw" if "." not in b else "none")
''', ["XOX;OXO;OOX", "XOX;XOO;OXX", "XX.;OO.;...", "OOO;XX.;X..", "...;...;..."])

task("bowling", "The input is the pins knocked down by each roll of a complete ten-pin bowling game, separated by spaces. Print the total score (strike: 10 plus the next two rolls; spare: 10 plus the next roll; the tenth frame may have bonus rolls).",
     r'''
r=list(map(int,input().split()))
s=0;i=0
for f in range(10):
    if r[i]==10: s+=10+r[i+1]+r[i+2];i+=1
    elif r[i]+r[i+1]==10: s+=10+r[i+2];i+=2
    else: s+=r[i]+r[i+1];i+=2
print(s)
''', ["10 10 10 10 10 10 10 10 10 10 10 10", "9 0 9 0 9 0 9 0 9 0 9 0 9 0 9 0 9 0 9 0", "5 5 5 5 5 5 5 5 5 5 5 5 5 5 5 5 5 5 5 5 5", "10 7 3 9 0 10 0 8 8 2 0 6 10 10 10 8 1", "0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 10 1 0"])

task("stock_profit", "The input is daily prices separated by spaces. Buy once and sell once on a later day. Print the largest possible profit, or 0 if no profit is possible.",
     r'''
p=list(map(int,input().split()))
lo=p[0];best=0
for x in p:
    lo=min(lo,x);best=max(best,x-lo)
print(best)
''', ["7 1 5 3 6 4", "7 6 4 3 1", "1 2", "3", "2 4 1 9 0 3"])

task("meeting_rooms", "The input is meetings separated by commas, each `START-END` (integers, the meeting occupies the time from START up to but not including END). Print the smallest number of rooms needed so that no two meetings in one room overlap.",
     r'''
ev=[]
for m in input().split(","):
    a,b=map(int,m.split("-"));ev+=[(a,1),(b,-1)]
ev.sort(key=lambda e:(e[0],e[1]))
c=best=0
for _,d in ev:
    c+=d;best=max(best,c)
print(best)
''', ["1-4,2-5,7-9", "0-30,5-10,15-20", "1-2,2-3,3-4", "1-10,1-10,1-10", "5-6"])

task("determinant", "The input is a square integer matrix (rows separated by `;`, numbers by spaces), at most 5 by 5. Print its determinant.",
     r'''
m=[list(map(int,r.split())) for r in input().split(";")]
def det(a):
    if len(a)==1: return a[0][0]
    return sum((-1)**j*a[0][j]*det([r[:j]+r[j+1:] for r in a[1:]]) for j in range(len(a)))
print(det(m))
''', ["1 2;3 4", "2 0 1;1 3 2;1 1 1", "5", "1 2 3;4 5 6;7 8 9", "2 -1 0 3;1 4 2 0;0 1 -3 2;3 0 1 1"])

task("path_sum", "The input is a grid of integers (rows separated by `;`, numbers by spaces). Starting at the top-left cell and moving only right or down to the bottom-right cell, print the largest possible sum of the visited cells.",
     r'''
g=[list(map(int,r.split())) for r in input().split(";")]
h=len(g);w=len(g[0])
for i in range(h):
    for j in range(w):
        if i or j:
            g[i][j]+=max(g[i-1][j] if i else -10**18, g[i][j-1] if j else -10**18)
print(g[-1][-1])
''', ["1 3 1;1 5 1;4 2 1", "1 2 3", "5", "-1 -2;-3 -4", "1 2;3 4;5 6"])

task("change_coins", "The input is `AMOUNT | C1 C2 ...` (coin values). Print the fewest coins that make AMOUNT exactly, as coin values from largest to smallest separated by spaces; print impossible if it cannot be done, and nothing but an empty line for amount 0. Among answers with the fewest coins, print the one that is largest when compared value by value from the start.",
     r'''
a,c=input().split("|")
a=int(a);cs=sorted(map(int,c.split()),reverse=True)
best=[None]*(a+1);best[0]=[]
for v in range(1,a+1):
    for x in cs:
        if x<=v and best[v-x] is not None:
            cand=sorted(best[v-x]+[x],reverse=True)
            if best[v] is None or len(cand)<len(best[v]) or (len(cand)==len(best[v]) and cand>best[v]):
                best[v]=cand
print("impossible" if best[a] is None else " ".join(map(str,best[a])))
''', ["11 | 1 2 5", "3 | 2", "6 | 1 3 4", "0 | 1", "27 | 1 7 10"])

task("caesar_crack", "The input is an English sentence encrypted with a Caesar shift of lowercase letters (other characters unchanged). Assume the most frequent letter of the plain text is e (if several letters are equally frequent, take the alphabetically first). Print the decrypted sentence.",
     r'''
s=input()
from collections import Counter
c=Counter(ch for ch in s if ch.islower())
m=sorted(c.items(),key=lambda kv:(-kv[1],kv[0]))[0][0]
k=(ord(m)-ord("e"))%26
print("".join(chr((ord(ch)-97-k)%26+97) if ch.islower() else ch for ch in s))
''', ["wkh wuhh vhhv wkh vhd", "e", "hello there everyone, here we meet", "bqqmf boe qfbs"])
