"""Benchmark C, suite 40: tasks with hidden tests.

Every program reads ONE line from standard input and prints the answer. The
model sees the statement and the first input with its expected output; the
program must also pass the hidden inputs (so printing the expected answer
does not work). Expected outputs come from the Python reference solutions.
`perf: True` tasks also time the last (large) input.

Tasks alternate between two halves: "dev" (failures there may be studied and used to
improve the language and the prompt) and "test" (only measured, never inspected), so
that reported numbers are not fitted to the benchmark.
"""

T = []


def task(id, statement, ref, inputs, perf=False, cat=""):
    T.append({"id": id, "statement": statement, "ref": ref, "inputs": inputs, "perf": perf, "cat": cat, "split": "dev" if len(T) % 2 == 0 else "test"})


# ------------------------------------------------------------------ strings
task("reverse_words", "The input is a line of words separated by single spaces. Print the words in reverse order, separated by single spaces.",
     "print(' '.join(input().split()[::-1]))", ["the quick brown fox", "a b", "one"], cat="str")
task("vowel_count", "The input is a line of words separated by spaces. For each word print the word, a space and its number of vowels (a e i o u, case-insensitive), one word per line.",
     "for w in input().split():\n    print(w, sum(c in 'aeiouAEIOU' for c in w))", ["Hello World Deem", "rhythm queue", "Banana"], cat="str")
task("palindrome", "The input is a word. Print yes if it reads the same backwards (case-insensitive), otherwise no.",
     "s=input().strip().lower()\nprint('yes' if s==s[::-1] else 'no')", ["Level", "hello", "Abba"], cat="str")
task("caesar", "The input is a shift k (an integer, may be negative) followed by a space and a text of lowercase letters and spaces. Shift every letter by k positions in the alphabet (wrapping around), keep spaces, and print the result.",
     "k,_,t=input().partition(' ')\nk=int(k)\nprint(''.join(chr((ord(c)-97+k)%26+97) if c.isalpha() else c for c in t))", ["3 hello world", "-1 abc", "27 zz top"], cat="str")
task("most_common_letter", "The input is a line of text. Print the letter (a-z, case-insensitive, ignore everything else) that occurs most often; on a tie print the alphabetically first one.",
     "from collections import Counter\nc=Counter(ch for ch in input().lower() if 'a'<=ch<='z')\nprint(min(c, key=lambda x:(-c[x],x)))", ["Hello World", "abcabc zz", "Mississippi"], cat="str")
task("capitalize", "The input is a line of lowercase words separated by single spaces. Print it with the first letter of every word in upper case.",
     "print(' '.join(w[0].upper()+w[1:] for w in input().split()))", ["hello big world", "a", "deem is fast"], cat="str")
task("rle", "The input is a non-empty string of letters. Print its run-length encoding: for every run of equal letters, the letter followed by the run length (e.g. aaabcc -> a3b1c2).",
     "s=input().strip()\nout=[]\ni=0\nwhile i<len(s):\n    j=i\n    while j<len(s) and s[j]==s[i]: j+=1\n    out.append(s[i]+str(j-i))\n    i=j\nprint(''.join(out))", ["aaabcc", "abc", "zzzzzzzzzzzz"], cat="str")
task("longest_word", "The input is a line of words separated by spaces. Print the longest word; on a tie print the first one.",
     "ws=input().split()\nprint(max(ws,key=len))", ["a quick brownish fox", "aa bb", "x"], cat="str")
task("anagram", "The input is two words separated by a space. Print yes if they are anagrams of each other (same letters, case-insensitive), otherwise no.",
     "a,b=input().lower().split()\nprint('yes' if sorted(a)==sorted(b) else 'no')", ["Listen Silent", "abc abd", "aab aba"], cat="str")
task("unique_chars", "The input is a string. Print it with repeated characters removed, keeping the first occurrence of each character in order.",
     "s=input()\nseen=set()\nprint(''.join(c for c in s if not (c in seen or seen.add(c))))", ["programming", "aaaa", "abcabc"], cat="str")

# ------------------------------------------------------------------ numbers
task("fizzbuzz", "The input is an integer n. For i from 1 to n print Fizz if i is divisible by 3, Buzz if by 5, FizzBuzz if by both, otherwise i, one per line.",
     "n=int(input())\nfor i in range(1,n+1):\n    print('FizzBuzz' if i%15==0 else 'Fizz' if i%3==0 else 'Buzz' if i%5==0 else i)", ["15", "5", "1"], cat="num")
task("gcd_lcm", "The input is two positive integers a and b. Print their greatest common divisor and least common multiple separated by a space.",
     "import math\na,b=map(int,input().split())\nprint(math.gcd(a,b), a*b//math.gcd(a,b))", ["48 18", "7 5", "100 75"], cat="num")
task("digit_sum", "The input is a non-negative integer. Print the sum of its decimal digits.",
     "print(sum(map(int,input().strip())))", ["12345", "0", "999999999"], cat="num")
task("fib_n", "The input is an integer n (0 <= n <= 80). Print the n-th Fibonacci number (F0=0, F1=1).",
     "n=int(input())\na,b=0,1\nfor _ in range(n): a,b=b,a+b\nprint(a)", ["10", "0", "80"], cat="num")
task("binary", "The input is a non-negative integer. Print its binary representation without leading zeros (0 prints 0).",
     "print(bin(int(input()))[2:])", ["10", "0", "255"], cat="num")
task("perfect_numbers", "The input is an integer n. Print all perfect numbers <= n (a number equal to the sum of its proper divisors), separated by spaces; print none if there are none.",
     "n=int(input())\nr=[str(k) for k in range(2,n+1) if sum(d for d in range(1,k) if k%d==0)==k]\nprint(' '.join(r) if r else 'none')", ["30", "5", "500"], cat="num")
task("collatz_steps", "The input is a positive integer n. Print the number of steps of the Collatz sequence to reach 1 (n -> n/2 if even, else 3n+1).",
     "n=int(input())\nc=0\nwhile n!=1:\n    n=n//2 if n%2==0 else 3*n+1\n    c+=1\nprint(c)", ["6", "1", "27"], cat="num")
task("is_prime", "The input is an integer n >= 0. Print yes if it is prime, otherwise no.",
     "n=int(input())\nprint('yes' if n>1 and all(n%d for d in range(2,int(n**0.5)+1)) else 'no')", ["97", "1", "1000003"], cat="num")
task("count_primes", "The input is an integer n. Print how many primes are below n and the largest of them, separated by a space (n >= 3).",
     "n=int(input())\ns=bytearray([1])*n\ns[0]=s[1]=0\nfor i in range(2,int(n**0.5)+1):\n    if s[i]: s[i*i::i]=bytearray(len(range(i*i,n,i)))\nps=[i for i in range(n) if s[i]]\nprint(len(ps), ps[-1])", ["30", "3", "2000000"], perf=True, cat="num")
task("collatz_longest", "The input is an integer n. Among starting numbers 1..n print the one whose Collatz sequence needs the most steps to reach 1, and the number of steps, separated by a space (smallest number on ties).",
     "n=int(input())\nbest=0\nbn=1\nfor s in range(1,n+1):\n    x=s\n    c=0\n    while x!=1:\n        x=x//2 if x%2==0 else 3*x+1\n        c+=1\n    if c>best: best,bn=c,s\nprint(bn,best)", ["10", "1", "300000"], perf=True, cat="num")
task("sum_sq_mod", "The input is an integer n. Print the sum of (i*i) mod 7 for i from 0 to n-1.",
     "n=int(input())\nprint(sum(i*i%7 for i in range(n)))", ["10", "1", "10000000"], perf=True, cat="num")

# ------------------------------------------------------------------ arrays
task("two_sum", "The input is a target integer followed by a list of integers, all separated by spaces. Print the indices i<j (0-based) of the first pair (smallest i, then smallest j) whose values add up to the target, separated by a space; print none if there is none.",
     "t,*xs=map(int,input().split())\nfor i in range(len(xs)):\n    for j in range(i+1,len(xs)):\n        if xs[i]+xs[j]==t:\n            print(i,j); raise SystemExit\nprint('none')", ["9 2 7 11 15", "6 3 2 4", "100 1 2 3"], cat="arr")
task("dedupe", "The input is a list of integers separated by spaces. Print them without duplicates, keeping the first occurrence order, separated by spaces.",
     "seen=[]\nfor x in input().split():\n    if x not in seen: seen.append(x)\nprint(' '.join(seen))", ["3 1 3 2 1 5 2", "7 7 7", "1 2 3"], cat="arr")
task("second_largest", "The input is a list of integers separated by spaces. Print the second largest distinct value, or none if there is no such value.",
     "xs=sorted(set(map(int,input().split())))\nprint(xs[-2] if len(xs)>1 else 'none')", ["4 1 9 9 7", "5 5", "-1 -5 -3"], cat="arr")
task("rotate", "The input is k followed by a list of integers, separated by spaces. Rotate the list to the right by k positions (k may exceed the length) and print it separated by spaces.",
     "k,*xs=map(int,input().split())\nk%=len(xs)\nprint(' '.join(map(str,xs[-k:]+xs[:-k] if k else xs)))", ["2 1 2 3 4 5", "0 1 2", "7 1 2 3"], cat="arr")
task("max_subarray", "The input is a list of integers separated by spaces. Print the largest sum of a non-empty contiguous subarray.",
     "xs=list(map(int,input().split()))\nbest=cur=xs[0]\nfor x in xs[1:]:\n    cur=max(x,cur+x)\n    best=max(best,cur)\nprint(best)", ["-2 1 -3 4 -1 2 1 -5 4", "-3 -1 -2", "5"], cat="arr")
task("prefix_sums", "The input is a list of integers separated by spaces. Print the running sums separated by spaces.",
     "import itertools\nprint(' '.join(map(str,itertools.accumulate(map(int,input().split())))))", ["1 2 3 4", "5", "-1 1 -1 1"], cat="arr")
task("merge_sorted", "The input is two sorted lists of integers separated by a | character, e.g. 1 4 9 | 2 3. Print the merged sorted list separated by spaces.",
     "a,b=input().split('|')\nprint(' '.join(map(str,sorted(list(map(int,a.split()))+list(map(int,b.split()))))))", ["1 4 9 | 2 3 10 12", "1 | 0", "5 6 | 1 2 7"], cat="arr")
task("moving_avg", "The input is a window size k followed by a list of integers, separated by spaces. Print the integer part (floor) of the average of every window of k consecutive values, separated by spaces.",
     "k,*xs=map(int,input().split())\nprint(' '.join(str(sum(xs[i:i+k])//k) for i in range(len(xs)-k+1)))", ["3 1 2 3 4 5 6", "1 7 8", "2 10 0 5"], cat="arr")
task("binary_search", "The input is a target followed by a sorted list of distinct integers, separated by spaces. Print the 0-based index of the target, or -1 if it is absent.",
     "t,*xs=map(int,input().split())\nprint(xs.index(t) if t in xs else -1)", ["9 1 3 5 7 9 11", "4 1 3 5", "1 1"], cat="arr")
task("transpose", "The input is a matrix: rows separated by ; and numbers in a row separated by spaces, e.g. 1 2 3;4 5 6. Print its transpose in the same format.",
     "rows=[r.split() for r in input().split(';')]\nprint(';'.join(' '.join(c) for c in zip(*rows)))", ["1 2 3;4 5 6", "7", "1 2;3 4;5 6"], cat="arr")
task("row_sums", "The input is a matrix: rows separated by ; and integers separated by spaces. Print the sum of each row separated by spaces.",
     "print(' '.join(str(sum(map(int,r.split()))) for r in input().split(';')))", ["1 2 3;4 5 6", "10", "1 -1;2 2;0 0"], cat="arr")

# ------------------------------------------------------------------ data
task("word_freq", "The input is a line of lowercase words separated by spaces. Print the 3 most frequent words with their counts, one per line as word count, most frequent first; ties are broken by the earlier first occurrence. Print fewer lines if there are fewer distinct words.",
     "ws=input().split()\nc={}\nfor w in ws: c[w]=c.get(w,0)+1\nfor w in sorted(c,key=lambda w:(-c[w],ws.index(w)))[:3]: print(w,c[w])", ["the cat and the hat and the bat", "a b", "x x y y z z z"], cat="data")
task("group_first_letter", "The input is a line of lowercase words separated by spaces. For every first letter (alphabetical order) print the letter, a colon and the number of words starting with it, one per line, e.g. a:2.",
     "c={}\nfor w in input().split(): c[w[0]]=c.get(w[0],0)+1\nfor k in sorted(c): print(f'{k}:{c[k]}')", ["apple avocado banana cherry", "zebra", "b a b"], cat="data")
task("median", "The input is a list of integers separated by spaces. Print the median; for an even count print the floor of the average of the two middle values.",
     "xs=sorted(map(int,input().split()))\nn=len(xs)\nprint(xs[n//2] if n%2 else (xs[n//2-1]+xs[n//2])//2)", ["3 1 2", "4 1 3 2", "7"], cat="data")
task("mode", "The input is a list of integers separated by spaces. Print the most frequent value; on a tie print the smallest.",
     "from collections import Counter\nc=Counter(map(int,input().split()))\nprint(min(c,key=lambda x:(-c[x],x)))", ["1 2 2 3 3", "5", "4 4 1 1 9"], cat="data")
task("sort_by_len", "The input is a line of words separated by spaces. Print them sorted by length, then alphabetically, separated by spaces.",
     "print(' '.join(sorted(input().split(),key=lambda w:(len(w),w))))", ["banana kiwi apple fig", "b a", "ccc bb a"], cat="data")
task("histogram", "The input is a list of integers from 0 to 99 separated by spaces. For each bucket of ten (0-9, 10-19, ...) that contains at least one value, print the bucket start, a colon and the count, in increasing order, e.g. 10:3.",
     "c={}\nfor x in map(int,input().split()): c[x//10*10]=c.get(x//10*10,0)+1\nfor k in sorted(c): print(f'{k}:{c[k]}')", ["1 5 12 18 19 95", "0", "50 51 52 9"], cat="data")
task("range_stats", "The input is a list of integers separated by spaces. Print the minimum, the maximum and the sum, separated by spaces.",
     "xs=list(map(int,input().split()))\nprint(min(xs),max(xs),sum(xs))", ["3 -1 4 1 5", "7", "-2 -3"], cat="data")
task("dot_product", "The input is two lists of integers of equal length separated by a | character. Print their dot product (sum of pairwise products).",
     "a,b=input().split('|')\nprint(sum(x*y for x,y in zip(map(int,a.split()),map(int,b.split()))))", ["1 2 3 | 4 5 6", "0 | 9", "-1 2 | 3 4"], cat="arr")
