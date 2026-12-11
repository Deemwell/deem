# Deem Cookbook — канонические рецепты

Как правильно записать типичный процесс на Deem. Каждый рецепт — реальный файл в `examples/cookbook/`; он запускается в CI, а строки `//> выражение` проверяются командой `deem test`. Вывод ниже получен запуском, а не написан вручную.

Стандартные модули на Deem (`#name`): `collections` (counts, uniq, chunk, flatten, argmax, top, group), `text` (words, capitalize, padl, count_sub, is_digits), `csv` (csv_rows, csv_records, csv_column), `stats` (avg, median, variance, stdev), `mathx` (isprime, gcd, lcm, clampf).

## Read a file line by line

Count lines/words of a text file; `lines` returns [str].

```deem
p="cb_demo.txt" write(p,"alpha beta\ngamma\n")
n=0 w=0 @l:lines(p){n+=1 w+=len(split(l,""))}
print("lines {n} words {w}")
```

Вывод:
```
lines 2 words 3
```

## Parse CSV into records

Use std/csv: rows -> maps keyed by the header line.

```deem
#csv
data="name,age,city\nann,31,Oslo\nbob,25,Rome\n"
people=csv_records(data)
//> len(csv_records("a\n1\n2\n"))==2
@p:people{print(p["name"], int(p["age"])+1)}
```

Вывод:
```
ann 32
bob 26
```

## JSON in, JSON out

Parse with `json`, access with `.field`, serialise structs/maps with `tojson`.

```deem
R{count:int,total:float}
d=json('{"items":[{"price":2.5},{"price":4.0}]}')
prices=d.items|:float(_.price)
print(tojson(R(len(prices),sum(prices))))
```

Вывод:
```
{"count":2,"total":6.5}
```

## Group and count

Frequency table and grouping with std/collections.

```deem
#collections
words=split("to be or not to be","")
c=counts(words)
print(top(c,2), group(words,\w.len(w)))
```

Вывод:
```
["to", "be"] {2: ["to", "be", "or", "to", "be"], 3: ["not"]}
```

## Filter, map, reduce

Pipelines read left to right; `_` is the current element.

```deem
xs=1..<21
print(xs|?_%3==0|:_*_|sum, fold(xs,1,\a,x.a*x%1000003))
```

Вывод:
```
819 511524
```

## Sort by a key

`sortby` is stable; negate the key for descending order.

```deem
P{name:str,age:int}
ps=[P("ann",31),P("bob",25),P("cid",40)]
print(sortby(ps,\p.p.age)|:_.name, sortby(ps,\p.-p.age)[0].name)
```

Вывод:
```
["bob", "ann", "cid"] cid
```

## Errors and fallbacks

`a??b` catches any runtime error in `a`; `fail` raises.

```deem
conf=["port":"8080"]
port=int(conf["port"]??"80")
timeout=int(conf["timeout"]??"30")
parse(s)=int(s)??-1
//> parse("x")==-1
print(port, timeout, parse("42"), parse("4x2"))
```

Вывод:
```
8080 30 42 -1
```

## Structs and updates

Structs are values: copies are independent; nested updates are in place.

```deem
Acc{owner:str,balance:float}
deposit(a,x)={a.balance+=x a}
//> deposit(Acc("a",1.0),2.0).balance==3.0
a=Acc("ann",100.0) b=deposit(a,50) print(a.balance, b.balance)
```

Вывод:
```
100.0 150.0
```

## Matrices

`[[float]]` + `matmul`, or explicit loops.

```deem
m=[[1.0,2.0],[3.0,4.0]]
id=[[1.0,0.0],[0.0,1.0]]
t=0..<2|:{j=_ 0..<2|:m[_][j]}
print(matmul(m,id), t)
```

Вывод:
```
[[1.0, 2.0], [3.0, 4.0]] [[1.0, 3.0], [2.0, 4.0]]
```

## Parallel work

`|:` over a pure function runs on all cores automatically when the work is large enough.

```deem
score(x)={s=0 @i:0..<5000{s+=(x*i)%13} s}
r=0..<2000|:score(_)
print(r|sum)
```

Вывод:
```
55375365
```

## Recursion

Functions may recurse; mark nothing — purity and recursion are inferred.

```deem
fact(n)=n<2?1:n*fact(n-1)
hanoi(n)=n==0?0:2*hanoi(n-1)+1
//> fact(5)==120
//> hanoi(10)==1023
print(fact(15), hanoi(20))
```

Вывод:
```
1307674368000 1048575
```

## Building strings

Interpolation `{expr}` and `join`; `s+=..` appends in place.

```deem
label(w)="{w}:{len(w)}"
//> label("ab")=="ab:2"
out="" @w:["x","yy","zzz"]{out+=label(w)+";"}
print(out, join(1..<6,"-"), upper("done"))
```

Вывод:
```
x:1;yy:2;zzz:3; 1-2-3-4-5 DONE
```

## Write a report file

Build text, `write` it, `append`, read it back with `lines`.

```deem
#text
p="cb_report.txt" rows=["total: 3","max: 9"]
write(p,join(rows,"\n")+"\n") append(p,"done\n")
print(len(lines(p)), capitalize(read(p)[0..<5]))
```

Вывод:
```
3 Total
```

## Search in sorted data

Classic loop with early return `^`.

```deem
bs(a,t)={lo=0 hi=len(a)-1 @lo<=hi{m=(lo+hi)/2 a[m]==t?^m; a[m]<t?lo=m+1:hi=m-1} -1}
//> bs([1,3,5,7],5)==2
//> bs([1,3,5,7],4)==-1
print(bs(0..<100|:_*2,64))
```

Вывод:
```
32
```

## Fast numeric code

Functions over int/float compile to native code with `deem run --jit` or `deem build`.

```deem
pi(n)={s=0.0 @k:0..<n{s+=(k%2==0?1.0:-1.0)/float(2*k+1)} 4.0*s}
//> pi(1000)>3.14&&pi(1000)<3.15
print(pi(1000000))
```

Вывод:
```
3.1415916535897743
```

## Command-line arguments and timing

`args()` gives [str] after `--`; `time()` is wall-clock seconds.

```deem
a=args() t=time()
n=len(a)>0?int(a[0])??10:10
s=0 @i:0..<n{s+=i}
print(s, time()-t>=0.0)
```

Вывод:
```
45 true
```
