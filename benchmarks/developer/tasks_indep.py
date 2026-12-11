"""Benchmark C, "indep" suite: 20 tasks chosen from an external list, not by the author.

Source: Rosetta Code, Category:Programming_Tasks (1363 tasks on 2026-11-16).
Rule fixed before looking at the result: every 23rd task in the category's order, starting
with the 12th (index 11). A task is skipped when it needs graphics, sound, a GUI, the network,
files, OS features or concurrency, is interactive, demonstrates a language feature, has no
single answer for a given input, or has no reference solution within seconds.
Skipped: Approximate equality (tolerance unspecified), Bitmap/Read an image through a pipe,
Chat server, Closures/Value capture, Documentation, Experimental Verification of the NKTg Law
(not an algorithm task), Generate Chess960 starting position (random), Hello world/Newbie,
Horse racing (one fixed dataset, judgement), Keyboard macros, Erdős–Woods numbers (no reference
within seconds). Taken in order until 20: the list below.
Each task is turned into "one line of input -> answer" so that hidden tests exist; the
statement keeps Rosetta's definition.
"""

T = []


def task(id, statement, ref, inputs, perf=False, cat="indep"):
    T.append({"id": id, "statement": statement, "ref": ref, "inputs": inputs, "perf": perf, "cat": cat, "split": "dev" if len(T) % 2 == 0 else "test"})


task("a_plus_b", "The input is two integers A and B separated by a space. Print A+B.",
     r'''
a,b=map(int,input().split());print(a+b)
''', ["2 3", "-1000 1000", "0 0", "123456789 987654321"])

task("aks_test", "The input is an integer p (2 <= p <= 40). Print the coefficients of the expansion of (x-1)^p from the highest power down to the constant term, separated by spaces, and on a second line print prime if every coefficient other than the first and the last is divisible by p (the AKS test), otherwise composite.",
     r'''
from math import comb
p=int(input())
c=[comb(p,k)*(-1)**k for k in range(p+1)]
print(" ".join(map(str,c)))
print("prime" if all(x%p==0 for x in c[1:-1]) else "composite")
''', ["7", "2", "9", "13", "35"])

task("attractive_numbers", "A number is attractive if the number of its prime factors, counted with multiplicity, is itself prime (20 = 2*2*5 has 3 prime factors, so it is attractive). The input is an integer N. Print all attractive numbers from 1 to N in increasing order separated by spaces.",
     r'''
n=int(input())
def cnt(x):
    c=0;p=2
    while p*p<=x:
        while x%p==0: x//=p;c+=1
        p+=1
    return c+(x>1)
def isp(k): return k>1 and all(k%d for d in range(2,int(k**0.5)+1))
print(" ".join(str(i) for i in range(1,n+1) if isp(cnt(i))))
''', ["120", "10", "1", "50"])

task("bernstein_basis", "The input is the coefficients a0 a1 ... an (integers, n <= 3) of a polynomial a0 + a1*t + ... + an*t^n. Print its coefficients in the Bernstein basis of the same degree n, b_k = sum over i <= k of C(k,i)/C(n,i) * a_i, as reduced fractions p/q (an integer value without /1), separated by spaces.",
     r'''
from fractions import Fraction
from math import comb
a=list(map(int,input().split()));n=len(a)-1
out=[]
for k in range(n+1):
    v=sum(Fraction(comb(k,i),comb(n,i))*a[i] for i in range(k+1))
    out.append(str(v.numerator) if v.denominator==1 else f"{v.numerator}/{v.denominator}")
print(" ".join(out))
''', ["1 0 0", "1 2 3", "0 1", "1 -1 1 -1", "5"])

task("calendar_month", "The input is a year and a month (`YYYY M`). Print the calendar of that month: a header line `Mo Tu We Th Fr Sa Su`, then one line per week, each day as a 2-character right-aligned number and days separated by one space, with empty days before the 1st shown as two spaces; remove trailing spaces from every line.",
     r'''
import calendar
y,m=map(int,input().split())
print("Mo Tu We Th Fr Sa Su")
for w in calendar.monthcalendar(y,m):
    print(" ".join(f"{d:2}" if d else "  " for d in w).rstrip())
''', ["2024 2", "1969 7", "2000 1", "2026 11", "2023 10"])

task("lexical_analyzer", "The input is one line of a tiny language. Split it into tokens and print them separated by spaces as Kind:text, where Kind is Keyword (if, while, print), Identifier (a letter followed by letters, digits or _), Integer (digits), Op (one of == != <= >= < > = + - * / ( ) { } ;), or String (a double-quoted text without escapes, printed with its quotes). Spaces separate tokens and are not printed; for any other character print Error:<char> and stop.",
     r'''
import re
s=input()
pat=re.compile(r'\s*(?:(?P<s>"[^"]*")|(?P<i>[A-Za-z][A-Za-z0-9_]*)|(?P<n>\d+)|(?P<o>==|!=|<=|>=|[<>=+\-*/(){};]))')
out=[];p=0
while True:
    m=pat.match(s,p)
    rest=s[p:].lstrip()
    if not rest: break
    if not m or m.end()==p:
        out.append("Error:"+rest[0]);break
    if m.group("s"): out.append("String:"+m.group("s"))
    elif m.group("i"): out.append(("Keyword:" if m.group("i") in ("if","while","print") else "Identifier:")+m.group("i"))
    elif m.group("n"): out.append("Integer:"+m.group("n"))
    else: out.append("Op:"+m.group("o"))
    p=m.end()
print(" ".join(out))
''', ['count = 1; while (count < 10) { print(count); count = count + 1; }', 'if (a >= 42) print("yes");', 'x_1=x_1*2-7', 'a = b # c', 'print "hi" ; z'])

task("count_octal", "The input is an integer N. Print the numbers from 0 to N written in base 8, separated by spaces.",
     r'''
n=int(input());print(" ".join(format(i,"o") for i in range(n+1)))
''', ["10", "0", "64", "7"])

task("damm_algorithm", "The input is a string of decimal digits whose last digit is a Damm check digit. Using the standard Damm quasigroup table (rows 0..9: 0317598642, 7092154863, 4206871359, 1750983426, 6123045978, 3674209581, 5869720134, 8945362017, 9438617205, 2581436790), start with interim 0, for each digit set interim = table[interim][digit]; print valid if the final interim is 0, otherwise invalid.",
     r'''
t=["0317598642","7092154863","4206871359","1750983426","6123045978","3674209581","5869720134","8945362017","9438617205","2581436790"]
i=0
for c in input().strip(): i=int(t[i][int(c)])
print("valid" if i==0 else "invalid")
''', ["5724", "5727", "112946", "112949", "0"])

task("unique_chars", "The input is a line of text. If all its characters are different print unique; otherwise print the first character that occurs again, followed by the 0-based positions of its first two occurrences, separated by spaces (the first repeated character is the one whose second occurrence comes earliest).",
     r'''
s=input();seen={}
for i,c in enumerate(s):
    if c in seen: print(c,seen[c],i);break
    seen[c]=i
else: print("unique")
''', ["abcABC", "XYZ ZYX", "1234567890ABCDEFGHIJKLMN0PQRSTUVWXYZ", "aa", "x"])

task("egyptian_division", "The input is a dividend and a divisor (positive integers). Divide them with Egyptian division: build rows (2^i, 2^i*divisor) while 2^i*divisor <= dividend; then, from the last row back to the first, add a row's doubling to an accumulator when that keeps it <= dividend, adding its power of two to the answer. Print the answer (the quotient) and the remainder (dividend - accumulator), separated by a space.",
     r'''
a,d=map(int,input().split())
rows=[];p=1
while p*d<=a: rows.append((p,p*d));p*=2
ans=acc=0
for p,v in reversed(rows):
    if acc+v<=a: acc+=v;ans+=p
print(ans,a-acc)
''', ["580 34", "100 7", "5 9", "1 1", "1000000 3"])

task("faulhaber_formula", "The input is an integer p (0 <= p <= 9). The sum 1^p + 2^p + ... + n^p is a polynomial in n of degree p+1 (Faulhaber's formula, with Bernoulli number B1 = +1/2). Print its coefficients for n^(p+1), n^p, ..., n^1 as reduced fractions p/q (an integer without /1), separated by spaces.",
     r'''
from fractions import Fraction
from math import comb
p=int(input())
B=[Fraction(1)]
for m in range(1,p+1):
    B.append(-sum(comb(m+1,k)*B[k] for k in range(m))/(m+1))
if p>=1: B[1]=Fraction(1,2)
co=[Fraction(comb(p+1,j))*B[j]/(p+1) for j in range(p+1)]
print(" ".join(str(c.numerator) if c.denominator==1 else f"{c.numerator}/{c.denominator}" for c in co))
''', ["0", "1", "2", "3", "9"])

task("line_intersection", "The input is eight numbers x1 y1 x2 y2 x3 y3 x4 y4: line 1 goes through (x1,y1) and (x2,y2), line 2 through (x3,y3) and (x4,y4). Print the intersection point as x y with exactly two digits after the decimal point, or parallel if the lines do not intersect in one point.",
     r'''
x1,y1,x2,y2,x3,y3,x4,y4=map(float,input().split())
d=(x1-x2)*(y3-y4)-(y1-y2)*(x3-x4)
if abs(d)<1e-12: print("parallel")
else:
    a=x1*y2-y1*x2;b=x3*y4-y3*x4
    x=(a*(x3-x4)-(x1-x2)*b)/d;y=(a*(y3-y4)-(y1-y2)*b)/d
    print(f"{x+0.0:.2f} {y+0.0:.2f}")
''', ["4 0 6 10 0 3 10 7", "0 0 1 1 0 1 1 2", "0 0 2 2 0 2 2 0", "1 1 1 5 -3 2 4 2", "0 0 1 0 0 1 1 1"])

task("forward_difference", "The input is `K | X1 X2 ...`: an order K and a list of integers. Print the K-th forward difference of the list (the first difference of [a,b,c,..] is [b-a,c-b,..]; apply it K times), numbers separated by spaces; print an empty line if nothing is left.",
     r'''
k,xs=input().split("|")
a=list(map(int,xs.split()))
for _ in range(int(k)): a=[a[i+1]-a[i] for i in range(len(a)-1)]
print(" ".join(map(str,a)))
''', ["1 | 90 47 58 29 22 32 55 5 55 73", "2 | 90 47 58 29 22 32 55 5 55 73", "0 | 1 2 3", "9 | 90 47 58 29 22 32 55 5 55 73", "3 | 1 4 9 16 25"])

task("gstrans", "GSTrans encodes byte values 0-255 with printable characters: 0-31 as | followed by the character with code value+64 (|@ is 0, |A is 1, |[ is 27), 32-126 as the character itself except \" written |\" and | written ||, 127 as |?, and 128-255 as |! followed by the encoding of value-128. When decoding, a letter after | may also be lower case (|m is 13). The input is `enc V1,V2,...` (byte values) or `dec TEXT`. For enc print the GSTrans text; for dec print the byte values separated by commas.",
     r'''
op,arg=input().split(" ",1)
def enc(v):
    if v>=128: return "|!"+enc(v-128)
    if v<32: return "|"+chr(v+64)
    if v==127: return "|?"
    c=chr(v)
    return "|"+c if c in '"|' else c
def dec(s):
    out=[];i=0
    while i<len(s):
        hi=0
        while s.startswith("|!",i): hi+=128;i+=2
        if s[i]=="|":
            c=s[i+1];i+=2
            v=127 if c=="?" else ord(c) if c in '"|' else ord(c)&31
        else: v=ord(s[i]);i+=1
        out.append(hi+v)
    return out
print("".join(enc(int(x)) for x in arg.split(",")) if op=="enc" else ",".join(map(str,dec(arg))))
''', ["enc 12,72,101,108,108,111,7,10,13", "dec |m|j|@|e|!t|m|!|?", "dec |LHello|G|J|M", "enc 34,124,127,255,128", "enc 65,66,67"])

task("inconsummate_numbers", "A consummate number is a positive integer that equals N divided by the sum of the decimal digits of N for some positive integer N (47 = 846/18). The others are inconsummate (62 is the first). The input is an integer K. Print the first K inconsummate numbers separated by spaces.",
     r'''
k=int(input())
def ds(x): return sum(map(int,str(x)))
out=[];m=1
while len(out)<k:
    if not any(ds(m*s)==s for s in range(1,9*(len(str(m))+3)+1)): out.append(m)
    m+=1
print(" ".join(map(str,out)))
''', ["10", "1", "50", "25"])

task("jacobsthal_numbers", "Jacobsthal numbers: J0=0, J1=1, Jn=J(n-1)+2*J(n-2). Jacobsthal-Lucas numbers follow the same rule from 2, 1. Jacobsthal oblong numbers are Jn*J(n+1). Jacobsthal primes are the Jacobsthal numbers that are prime. The input is `KIND N` with KIND one of jacobsthal, lucas, oblong, primes. Print the first N numbers of that sequence (starting with n=0), separated by spaces.",
     r'''
kind,n=input().split();n=int(n)
def seq(a,b):
    while True: yield a;a,b=b,b+2*a
def isp(x):
    if x<2: return False
    i=2
    while i*i<=x:
        if x%i==0: return False
        i+=1
    return True
import itertools
if kind=="jacobsthal": r=list(itertools.islice(seq(0,1),n))
elif kind=="lucas": r=list(itertools.islice(seq(2,1),n))
elif kind=="oblong":
    j=list(itertools.islice(seq(0,1),n+1)); r=[j[i]*j[i+1] for i in range(n)]
else: r=list(itertools.islice((x for x in seq(0,1) if isp(x)),n))
print(" ".join(map(str,r)))
''', ["jacobsthal 30", "lucas 30", "oblong 20", "primes 8", "jacobsthal 1"])

task("last_list_item", "The input is a list of positive integers separated by spaces. Repeatedly remove the two smallest numbers and append their sum, until one number is left. Print that number.",
     r'''
a=list(map(int,input().split()))
while len(a)>1:
    a.sort();x,y=a[0],a[1];a=a[2:]+[x+y]
print(a[0])
''', ["6 81 243 14 25 49 123 69 11", "5", "1 1", "10 20 30 40"])

task("long_primes", "A long prime is a prime p whose reciprocal 1/p has a decimal period of length p-1 (7 is the first: 1/7 = 0.(142857)). The input is an integer N. Print all long primes not greater than N separated by spaces.",
     r'''
n=int(input())
def isp(x): return x>1 and all(x%d for d in range(2,int(x**0.5)+1))
def period(p):
    r=1
    for k in range(1,p):
        r=r*10%p
        if r==1: return k
    return 0
print(" ".join(str(p) for p in range(2,n+1) if isp(p) and p not in (2,5) and period(p)==p-1))
''', ["500", "7", "6", "100"])

task("lucas_lehmer", "The Lucas-Lehmer test: for an odd prime p, 2^p-1 is prime exactly when s(p-2) = 0 modulo 2^p-1, where s(0)=4 and s(i)=s(i-1)^2-2; 2^2-1 = 3 is prime as well. The input is an integer N (N <= 700). Print every prime p <= N for which 2^p-1 is prime, separated by spaces.",
     r'''
n=int(input())
def isp(x): return x>1 and all(x%d for d in range(2,int(x**0.5)+1))
out=[]
for p in range(2,n+1):
    if not isp(p): continue
    if p==2: out.append(2);continue
    m=(1<<p)-1;s=4
    for _ in range(p-2): s=(s*s-2)%m
    if s==0: out.append(p)
print(" ".join(map(str,out)))
''', ["100", "2", "650", "31"])

task("matrix_chain", "The input is the dimensions d0 d1 ... dn of a chain of matrices (matrix i is d(i-1) x d(i)). Print the smallest number of scalar multiplications needed to multiply the whole chain (0 for a single matrix).",
     r'''
d=list(map(int,input().split()));n=len(d)-1
m=[[0]*n for _ in range(n)]
for L in range(2,n+1):
    for i in range(n-L+1):
        j=i+L-1
        m[i][j]=min(m[i][k]+m[k+1][j]+d[i]*d[k+1]*d[j+1] for k in range(i,j))
print(m[0][n-1])
''', ["5 6 3 1", "1 5 25 30 100 70 2 1 100 250 1 1000 2", "1000 1 500 12 1 700 2500 3 2 5 14 10", "10 20", "40 20 30 10 30"])
