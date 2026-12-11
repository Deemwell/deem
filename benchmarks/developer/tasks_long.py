"""Benchmark C, "long" suite: 18 tasks that need 15-60 lines of Python (parsers, graph
search, simulations, dynamic programming). Same rules as tasks40.py: one line of standard
input, hidden tests, dev/test halves."""

T = []


def task(id, statement, ref, inputs, perf=False, cat="long"):
    T.append({"id": id, "statement": statement, "ref": ref, "inputs": inputs, "perf": perf, "cat": cat, "split": "dev" if len(T) % 2 == 0 else "test"})


task("expr_eval", "The input is an arithmetic expression with non-negative integers, the operators + - * / and parentheses, possibly with spaces. Evaluate it with the usual precedence; / is integer division rounding down (floor). Print the result.",
     r'''
import re
toks=re.findall(r"\d+|[-+*/()]",input())
pos=0
def prim():
    global pos
    t=toks[pos]; pos+=1
    if t=="(":
        v=expr(); pos+=1
        return v
    return int(t)
def term():
    global pos
    v=prim()
    while pos<len(toks) and toks[pos] in "*/":
        op=toks[pos]; pos+=1
        r=prim()
        v=v*r if op=="*" else v//r
    return v
def expr():
    global pos
    v=term()
    while pos<len(toks) and toks[pos] in "+-":
        op=toks[pos]; pos+=1
        r=term()
        v=v+r if op=="+" else v-r
    return v
print(expr())
''', ["2+3*4", "(1+2)*(3+4)-10/3", "100/(2+3)*2-(7-9)*3", "7"])

task("roman", "The input is either `to N` (1 <= N <= 3999) or `from R` where R is a Roman numeral. For `to` print the Roman numeral of N; for `from` print the integer value of R.",
     r'''
m,x=input().split()
vals=[(1000,"M"),(900,"CM"),(500,"D"),(400,"CD"),(100,"C"),(90,"XC"),(50,"L"),(40,"XL"),(10,"X"),(9,"IX"),(5,"V"),(4,"IV"),(1,"I")]
if m=="to":
    n=int(x); out=""
    for v,s in vals:
        while n>=v: out+=s; n-=v
    print(out)
else:
    n=0; i=0
    for v,s in vals:
        while x[i:i+len(s)]==s: n+=v; i+=len(s)
    print(n)
''', ["to 1994", "from MCMXCIV", "to 3888", "from XLII"])

task("life", "The input is a grid and a step count separated by ` | `: grid rows are separated by ; and consist of the characters 0 and 1. Run Conway's Game of Life for that many steps (cells outside the grid are dead) and print the grid in the same format.",
     r'''
g,s=input().split(" | ")
g=[list(map(int,r)) for r in g.split(";")]
R,C=len(g),len(g[0])
for _ in range(int(s)):
    n=[[0]*C for _ in range(R)]
    for i in range(R):
        for j in range(C):
            c=sum(g[a][b] for a in range(max(0,i-1),min(R,i+2)) for b in range(max(0,j-1),min(C,j+2)))-g[i][j]
            n[i][j]=1 if c==3 or (c==2 and g[i][j]) else 0
    g=n
print(";".join("".join(map(str,r)) for r in g))
''', ["010;010;010 | 1", "0000;0110;0110;0000 | 5", "00100;10100;01100;00000;00000 | 4"])

task("maze", "The input is a maze: rows separated by ; made of # (wall), . (free), S (start) and E (end). Print the number of steps of the shortest path from S to E moving up, down, left or right, or -1 if E cannot be reached.",
     r'''
from collections import deque
g=input().split(";")
R,C=len(g),len(g[0])
for i in range(R):
    for j in range(C):
        if g[i][j]=="S": s=(i,j)
d={s:0}; q=deque([s]); ans=-1
while q:
    i,j=q.popleft()
    if g[i][j]=="E": ans=d[(i,j)]; break
    for a,b in ((i+1,j),(i-1,j),(i,j+1),(i,j-1)):
        if 0<=a<R and 0<=b<C and g[a][b]!="#" and (a,b) not in d:
            d[(a,b)]=d[(i,j)]+1; q.append((a,b))
print(ans)
''', ["S..;.#.;..E", "S#E", "S...#;.##.#;.#..E;.#.##;....."])

task("shortest_path", "The input is a list of undirected weighted edges and a query separated by ` | `: edges look like a-b:5 and are separated by commas; the query is two node names separated by a space. Print the length of the shortest path between the two nodes, or -1 if there is none.",
     r'''
import heapq
e,q=input().split(" | ")
g={}
for x in e.split(","):
    ab,w=x.split(":"); a,b=ab.split("-")
    g.setdefault(a,[]).append((b,int(w))); g.setdefault(b,[]).append((a,int(w)))
s,t=q.split()
d={s:0}; h=[(0,s)]
while h:
    c,u=heapq.heappop(h)
    if c>d.get(u,1e18): continue
    for v,w in g.get(u,[]):
        if c+w<d.get(v,1e18): d[v]=c+w; heapq.heappush(h,(c+w,v))
print(d.get(t,-1))
''', ["a-b:4,b-c:3,a-c:10 | a c", "a-b:1,c-d:1 | a d", "x-y:2,y-z:2,x-z:5,z-w:1,x-w:9 | x w", "a-b:7 | a a"])

task("bank", "The input is a list of commands separated by commas: `dep NAME AMOUNT` adds money, `wd NAME AMOUNT` withdraws, `tr FROM TO AMOUNT` transfers. Accounts start at 0 and are created when first mentioned. A withdrawal or transfer that would make a balance negative is ignored. Print every account as NAME=BALANCE sorted by name, separated by spaces.",
     r'''
b={}
for c in input().split(","):
    p=c.split()
    if p[0]=="dep":
        b[p[1]]=b.get(p[1],0)+int(p[2])
    elif p[0]=="wd":
        b.setdefault(p[1],0)
        if b[p[1]]>=int(p[2]): b[p[1]]-=int(p[2])
    else:
        b.setdefault(p[1],0); b.setdefault(p[2],0)
        if b[p[1]]>=int(p[3]): b[p[1]]-=int(p[3]); b[p[2]]+=int(p[3])
print(" ".join(f"{k}={b[k]}" for k in sorted(b)))
''', ["dep alice 50,wd alice 20,tr alice bob 10", "wd zed 5,dep amy 3,tr amy zed 4,tr amy zed 3", "dep a 10,dep b 5,tr a b 10,wd b 16,wd b 15"])

task("merge_intervals", "The input is a list of closed integer intervals like 1-3 separated by commas (start <= end, non-negative). Merge all overlapping or touching-by-overlap intervals (1-3 and 3-5 overlap; 1-2 and 3-4 do not) and print them sorted by start in the same format.",
     r'''
iv=sorted(tuple(map(int,x.split("-"))) for x in input().split(","))
out=[list(iv[0])]
for a,b in iv[1:]:
    if a<=out[-1][1]: out[-1][1]=max(out[-1][1],b)
    else: out.append([a,b])
print(",".join(f"{a}-{b}" for a,b in out))
''', ["1-3,2-6,8-10,15-18", "5-7,1-2,3-4", "1-10,2-3,4-5,10-12,20-20"])

task("wrap", "The input is a line width W, a space, and a text of words separated by single spaces (no word is longer than W). Break the text greedily into lines of at most W characters (words in a line are separated by one space) and print the lines joined by the | character.",
     r'''
w,_,t=input().partition(" ")
w=int(w); lines=[]; cur=""
for x in t.split():
    if cur and len(cur)+1+len(x)>w:
        lines.append(cur); cur=x
    else:
        cur=x if not cur else cur+" "+x
lines.append(cur)
print("|".join(lines))
''', ["10 the quick brown fox jumps over", "5 a bb ccc dddd eeeee", "20 one"])

task("matmul", "The input is two integer matrices separated by ` | `; rows are separated by ; and numbers by spaces. Print their matrix product in the same format (rows separated by ; numbers by spaces).",
     r'''
a,b=[[list(map(int,r.split())) for r in m.split(";")] for m in input().split(" | ")]
c=[[sum(a[i][k]*b[k][j] for k in range(len(b))) for j in range(len(b[0]))] for i in range(len(a))]
print(";".join(" ".join(map(str,r)) for r in c))
''', ["1 2;3 4 | 5 6;7 8", "1 2 3 | 4;5;6", "2 0;0 2;1 1 | 1 -1;3 4"])

task("lru", "The input is a cache capacity, a space, and commands separated by commas: `put KEY VALUE` stores a value (evicting the least recently used key when the cache is full; putting an existing key updates it and makes it most recent), `get KEY` reads a value and makes the key most recent. Print the result of every get (the value, or -1 if the key is absent) separated by spaces; print none if there were no gets.",
     r'''
cap,_,cmds=input().partition(" ")
cap=int(cap); d={}; out=[]
for c in cmds.split(","):
    p=c.split()
    if p[0]=="put":
        if p[1] in d: del d[p[1]]
        elif len(d)>=cap: del d[next(iter(d))]
        d[p[1]]=p[2]
    else:
        if p[1] in d:
            v=d.pop(p[1]); d[p[1]]=v; out.append(v)
        else: out.append("-1")
print(" ".join(out) if out else "none")
''', ["2 put a 1,put b 2,get a,put c 3,get b,get c", "1 put x 5,put y 6,get x,get y", "2 put a 1,put a 9,put b 2,put c 3,get a,get b", "3 put k 1"])

task("brackets", "The input is a string containing the brackets ( ) [ ] { } and possibly other characters. Print yes if all brackets are correctly matched and nested, otherwise print the 0-based position of the first character that makes the string invalid (an unmatched closing bracket), or the length of the string if brackets are left open at the end.",
     r'''
s=input().rstrip("\n")
st=[]; pairs={")":"(","]":"[","}":"{"}; ans="yes"
for i,c in enumerate(s):
    if c in "([{": st.append(c)
    elif c in pairs:
        if not st or st[-1]!=pairs[c]: ans=i; break
        st.pop()
else:
    if st: ans=len(s)
print(ans)
''', ["a(b[c]{d})", "(]", "((x)", "{[()]}[]"])

task("inventory", "The input is a list of sales separated by commas, each as ITEM:QUANTITY:PRICE_IN_CENTS. For every item print ITEM QUANTITY TOTAL (total quantity and total value in cents), one item per line, sorted by total value descending and then by item name.",
     r'''
q={}; v={}
for s in input().split(","):
    n,a,p=s.split(":")
    q[n]=q.get(n,0)+int(a); v[n]=v.get(n,0)+int(a)*int(p)
for n in sorted(q,key=lambda n:(-v[n],n)): print(n,q[n],v[n])
''', ["apple:3:150,pear:2:25,apple:1:150", "b:1:10,a:2:5", "x:1:1,y:1:1,z:5:100,x:2:1"])

task("sudoku", "The input is 81 digits (1-9): a completed 9x9 Sudoku grid row by row. Print valid if every row, every column and every 3x3 box contains each digit exactly once, otherwise print invalid.",
     r'''
s=input().strip()
g=[s[i*9:i*9+9] for i in range(9)]
ok=all(len(set(r))==9 for r in g) and all(len(set(g[i][j] for i in range(9)))==9 for j in range(9)) and all(len(set(g[a+i][b+j] for i in range(3) for j in range(3)))==9 for a in (0,3,6) for b in (0,3,6))
print("valid" if ok else "invalid")
''', ["534678912672195348198342567859761423426853791713924856961537284287419635345286179",
      "534678912672195348198342567859761423426853791713924856961537284287419635345286197",
      "123456789456789123789123456234567891567891234891234567345678912678912345912345678",
      "123456789234567891345678912456789123567891234678912345789123456891234567912345678"])

task("factorize", "The input is an integer n >= 2. Print its prime factorization in increasing order of primes, separated by spaces, writing p^k for a prime with exponent k > 1 and just p otherwise (e.g. 360 -> 2^3 3^2 5).",
     r'''
n=int(input()); out=[]; p=2
while p*p<=n:
    k=0
    while n%p==0: n//=p; k+=1
    if k: out.append(f"{p}^{k}" if k>1 else str(p))
    p+=1
if n>1: out.append(str(n))
print(" ".join(out))
''', ["360", "97", "1001", "600851475143"])

task("lcs", "The input is two words separated by a space. Print the length of their longest common subsequence.",
     r'''
a,b=input().split()
d=[[0]*(len(b)+1) for _ in range(len(a)+1)]
for i in range(len(a)):
    for j in range(len(b)):
        d[i+1][j+1]=d[i][j]+1 if a[i]==b[j] else max(d[i][j+1],d[i+1][j])
print(d[-1][-1])
''', ["ABCBDAB BDCABA", "abc xyz", "kitten sitting", "aaaa aa"])

task("anagram_groups", "The input is a line of lowercase words separated by spaces. Group the words that are anagrams of each other. Print one group per line: the words of the group sorted alphabetically and separated by spaces; print the groups sorted by their first word.",
     r'''
g={}
for w in input().split(): g.setdefault("".join(sorted(w)),[]).append(w)
for grp in sorted(sorted(v) for v in g.values()): print(" ".join(grp))
''', ["listen silent enlist google gogole cat act", "a b a", "tea eat ate tan nat bat"])

task("knapsack", "The input is a capacity, a space, and a list of items separated by commas, each as WEIGHT:VALUE (positive integers). Each item can be taken at most once. Print the maximum total value of items whose total weight does not exceed the capacity.",
     r'''
c,_,it=input().partition(" ")
c=int(c); d=[0]*(c+1)
for x in it.split(","):
    w,v=map(int,x.split(":"))
    for k in range(c,w-1,-1): d[k]=max(d[k],d[k-w]+v)
print(d[c])
''', ["10 5:10,4:40,6:30,3:50", "5 6:100", "50 10:60,20:100,30:120", "7 1:1,2:2,3:3,4:4"])

task("queens", "The input is an integer n (1 <= n <= 10). Print the number of ways to place n queens on an n x n chessboard so that no two attack each other.",
     r'''
n=int(input())
def go(r,cols,d1,d2):
    if r==n: return 1
    c=0
    for x in range(n):
        if x not in cols and r+x not in d1 and r-x not in d2:
            c+=go(r+1,cols|{x},d1|{r+x},d2|{r-x})
    return c
print(go(0,frozenset(),frozenset(),frozenset()))
''', ["4", "1", "6", "10"], perf=True)
