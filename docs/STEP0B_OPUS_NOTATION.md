# Шаг 0в: Opus проектирует собственную запись (B1)

Дата: 23.11.2026. Один субагент Opus, закрытая книга: прочитал только `lab/runs/0b/design_brief.txt` (цель, ограничения, 12 задач suite 40 — по 3 из каждой категории str/num/arr/data, только условия и первый пример), записал `design_answer.txt`. Время модели 63 с, ~56 тыс. токенов.

## Результат: нотация «TL» (terse line)
Opus сам выбрал **знакомые формы** — срезы и деление как в Python, фигурные скобки и тернарный оператор как в C, лямбды `x=>e` как в JS — и прямо объяснил это: «знакомость минимизирует колебания». Новое — только `I` (строка ввода), `p` (печать через пробел, список печатается элементами), `#x` (длина), `cnt`, `sortby`, `ints`, `sp`.

## Токены (o200k), 12 задач
Сравнение с итоговым прогоном Sonnet (те же задачи; у лучшего Python вычтена строка импорта).

| задача | TL (Opus) | Deem | Python | лучший Python (pymax) |
|---|---|---|---|---|
| reverse_words | 5 | 4 | 11 | 9 |
| caesar | 43 | 20 | 52 | 17 |
| rle | 41 | 17 | 69 | 17 |
| fizzbuzz | 39 | 38 | 70 | 35 |
| fib_n | 25 | 5 | 35 | 24 |
| collatz_steps | 31 | 34 | 49 | 39 |
| two_sum | 54 | 50 | 95 | 54 |
| rotate | 39 | 22 | 57 | 38 |
| merge_sorted | 20 | 19 | 36 | 7 |
| word_freq | 29 | 38 | 55 | 20 |
| mode | 22 | 24 | 48 | 22 |
| range_stats | 15 | 9 | 20 | 18 |
| **итого** | **363** | **280** | **597** | **300** |

Описание нотации: **774 токенов** (просили ≤ 600; описание Deem — 1466).

## Вывод
- TL на **+30% к Deem** и **+21% к лучшему Python**; выигрывает только у обычного Python (-39%).
- Причина видна по задачам: TL проигрывает там, где у Deem/pymax есть готовое слово (`caesar` 43 против 17–20, `rle` 41 против 17, `fib_n` 25 против 5, `merge_sorted` 20 против 7), и выигрывает или равен там, где слова нет (`collatz_steps`, `word_freq`, `mode`). Это повторяет главный вывод этапа 1: **выигрыш даёт знание готовых решений, а не синтаксис**; «вкус» модели — синтаксис Python/C с неявным вводом-выводом.
- Ценные находки TL для других рукавов: печать списка элементами через пробел и одна неявная строка ввода `I` (уже есть в Deem), `cnt` с порядком первого появления, `sortby` устойчивый.
- **B1 отклонена (refuted)**: запись хуже Deem и pymax по токенам; рукавом в шаг 1 не идёт. Второй раунд («ужми») не запускался: он сократил бы описание, но не добавил бы библиотечных слов, из-за которых TL проигрывает. Транслятор не писался, так как рукава не будет.

## Нотация (как её написал Opus)
```
TL ("terse line") - reference

PROGRAM: statements separated by newline or ';'. Blocks are { ... } and appear ONLY after a statement header (if/elif/else/for/while/fn). Comments: '//' to end of line.

INPUT/OUTPUT
- I : the first stdin line as a string (trailing newline removed).
- p e1,e2,... : print the values separated by one space, then newline. A list prints its elements space-separated. Strings print raw, ints in decimal.
- exit : stop the program immediately.

VALUES: int (unlimited size), string "..." (escapes \n \t \" \\), list [a,b], map {} (empty map literal; keys kept in insertion order), function. Falsy: 0, "", [], {}; everything else is truthy. Booleans are the ints 1/0.

VARIABLES: name=expr creates/overwrites. Parallel: a,b=b,a+b (right side evaluated first). Compound: += -= *= /= %=. Index assign: x[i]=e (list or map). Top level is global; fn bodies have local variables (they can read globals).

OPERATORS (loosest to tightest)
  c?a:b (right-assoc)   ||   &&   == != < <= > >=   a..b   + -   * / %   unary - ! #   postfix x[i] x[a:b] f(args)
- / is floor division, % is floor modulo (result has the sign of the divisor), so (x%26) is always 0..25.
- + : int add; list concat; if either side is a string, concatenation (the other side converted to text).
- #x : length of string/list/map.
- x[i] : index (negative counts from end); map lookup (error if missing). x[a:b], x[a:], x[:b] : slices of strings/lists, Python semantics.
- a..b : half-open integer range a, a+1, ..., b-1 (only usable in for).
- || && short-circuit. Comparison of strings is lexicographic.

STATEMENTS
- if c {..} elif c {..} else {..}
- while c {..}
- for x in E {..} : E is a range, list, string (each char), or map (each key).
- for i,x in E {..} : i is the 0-based index, x the element/char.
- break ; next (continue).
- fn name(a,b) {.. ret e ..} : defines a function; ret without value returns 0. Recursion allowed. Call name(x,y).
- lambda expression: x=>expr or (a,b)=>expr.

BUILT-INS
  int(s) str(x) ord(c) chr(n) abs(n)
  sp(s) split on runs of whitespace; sp(s,d) split on string d
  ints(s) = sp(s) with every part converted by int
  join(l,sep)  find(s,sub) (index or -1)  up(s) low(s)
  rev(x) reversed list/string   sort(l) ascending   sortby(l,f) stable ascending by f(x)
  sum(l) min(l) max(l)  range(a,b) list a..b-1
  map(l,f) filter(l,f)  push(l,x) appends in place
  keys(m) values(m) (insertion order)  has(m,k)  get(m,k,default)
  cnt(l) map element->count, keys in first-occurrence order
  sum/min/max/sort accept lists of ints or strings.
```

## Решения 12 задач
```
--- reverse_words
p rev(sp(I))
--- caesar
i=find(I," ");k=int(I[:i]);o=""
for c in I[i+1:] {o+=c==" "?" ":chr((ord(c)-97+k)%26+97)}
p o
--- rle
o="";n=0
for i,c in I {n+=1;if i==#I-1||I[i+1]!=c {o+=c+n;n=0}}
p o
--- fizzbuzz
for i in 1..int(I)+1 {p i%15==0?"FizzBuzz":i%3==0?"Fizz":i%5==0?"Buzz":i}
--- fib_n
a=0;b=1
for i in 0..int(I) {a,b=b,a+b}
p a
--- collatz_steps
n=int(I);s=0
while n>1 {n=n%2?3*n+1:n/2;s+=1}
p s
--- two_sum
a=ints(I);t=a[0];a=a[1:]
for i in 0..#a {for j in i+1..#a {if a[i]+a[j]==t {p i,j;exit}}}
p "none"
--- rotate
a=ints(I);k=a[0];a=a[1:];n=#a
if n {k%=n;a=a[n-k:]+a[:n-k]}
p a
--- merge_sorted
s=sp(I,"|")
p sort(ints(s[0])+ints(s[1]))
--- word_freq
d=cnt(sp(I))
for w in sortby(keys(d),w=>-d[w])[:3] {p w,d[w]}
--- mode
d=cnt(ints(I))
p sortby(sort(keys(d)),x=>-d[x])[0]
--- range_stats
a=ints(I)
p min(a),max(a),sum(a)
```
