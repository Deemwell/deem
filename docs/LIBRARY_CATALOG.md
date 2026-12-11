# Library catalog (frozen before the fresh task suite was written)

Classic building blocks by textbook area (algorithms courses, Rosetta Code "classic" tasks).
Rule: an entry is a general algorithm or data transformation with one exact meaning, not the
solution of a particular benchmark task. This file is committed before
`benchmarks/developer/tasks_fresh.py` exists, so the catalog cannot be tuned to that suite.

## Text
- `rle(s)` -> `[[char,count]]` runs of equal characters
- `unrle(pairs)` -> text
- `ispal(s)` -> bool
- `akey(w)` -> anagram key (sorted letters)
- `wraptext(ws,width)` -> lines (greedy word wrap)
- `roman(n)` / `unroman(s)` Roman numerals
- `caesar(s,k)` shift letters by k

## Numbers
- `factors(n)` -> `[[p,e]]` prime factorization
- `divisors(n)` -> sorted divisors
- `binom(n,k)`
- `isqrt(n)`
- `modpow(b,e,m)`
- `fib(n)`

## Sequences and dynamic programming
- `lis(xs)` length of the longest strictly increasing subsequence
- `lcs(a,b)` length of the longest common subsequence (texts or arrays)
- `edit(a,b)` Levenshtein distance
- `knap(cap,items)` 0/1 knapsack, items `[[w,v]]` -> best value
- `ways(amount,coins)` number of ways to make an amount
- `mincoins(amount,coins)` fewest coins (-1 if impossible)
- `runs(xs)` -> consecutive groups of equal elements
- `pairs(xs)` -> adjacent pairs `[[x0,x1],[x1,x2],..]`
- `argmax(xs)` / `argmin(xs)` first index of the largest / smallest
- `mergeiv(ivs)` merge overlapping intervals `[[a,b]]`
- `subsets(xs)` all subsets

## Graphs (nodes are any keys; `edges` is `[[u,v]]`)
- `adj(edges,directed)` -> `[node:[neighbours]]`
- `topo(edges)` -> topological order, smallest available node first ([] if there is a cycle)
- `comps(nodes,edges)` -> connected components (undirected), each sorted
- `dfs(start,nb)` -> nodes in depth-first order

## Grids and matrices
- `near8(i,j,h,w)` -> in-bounds 8-neighbours
- `rot90(m)` rotate clockwise
- `spiral(m)` elements in spiral order
- `det(m)` determinant (integer matrices)
- `cells(g,v)` -> `[[i,j]]` positions holding v
- `regions(g,v)` -> connected regions (4-neighbour) of cells holding v

## Stacks and parsing
- `calc(s)` evaluate an arithmetic expression (+ - * / with floor division, parentheses)
- `rpn(s)` evaluate a reverse Polish expression
- `unmatched(s)` index of the first bracket that does not match, len(s) if some stay open, -1 if balanced

## Regular expressions, number formatting, calendar (added in step 7lib)
- `refind(pat,s)` -> all non-overlapping matches as rows `[whole, group1, ..]` ("" for a group that did not take part); backtracking engine; supports `.` `[a-z]` `[^x]` `\d \w \s \D \W \S` `( )` `(?: )` `|` `* + ?` `{n}` `{n,m}` `{n,}` lazy `?` `^` `$`; a literal `{` in a string needs `\{`
- `fmtf(x,n)` -> text of x with n digits after the point (`fmtf(3.14159,2)` is `"3.14"`), like Python `f"{x:.2f}"`
- `weekday(y,m,d)` -> 0..6 (0 = Monday, like `date.weekday()`), `dayname(y,m,d)` -> "Monday".."Sunday", `mdays(y,m)` -> days in the month (leap years), `isleap(y)`; Gregorian calendar
- `monthgrid(y,m)` -> weeks (Monday first) of 7 day numbers, 0 outside the month, like `calendar.monthcalendar`
- `chr`/`ord` already exist as built-ins; multiple assignment and swap (`a,b=b,a`, `x,y=y,x+y`) already work

## Already in the library before this catalog
words ints title freq top mode unique mean median prefix window maxsub transpose rotate merge
bsearch pairsum gcd lcm digits base isprime primes tokens count zip flatten chunks groupby maxby
minby grid fill2 near4 bfs dijkstra mmul perms combos parts
