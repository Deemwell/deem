# Deem Prompt Pack

Набор инструкций для языковых моделей, которые должны писать код на Deem. Не привязан к конкретному поставщику: это обычный текст для system prompt и формат цикла «генерация → проверка → исправление».

**Рабочий промпт — [`spec/prompt_step9.txt`](../spec/prompt_step9.txt)** (≈ 1470 токенов o200k, `llm_bench.py --pack spec/prompt_step9.txt`). Он получен шагами 1–9 из `benchmarks/results/steps_sonnet.md`: стиль (разбор записей на имена, конвейеры вместо циклов с `push`), каталог библиотеки ([LIBRARY_CATALOG.md](LIBRARY_CATALOG.md)), «пиши программу сразу». Результаты Sonnet: с step 9 — suite 40: 773 токена кода против 1647 у Python (−53%), 40/40 с первой попытки; независимый набор Rosetta Code: −40% к Python, 19/20 (единственный провал — переполнение 64 бит, исправлено в пункте K). С предшественником step 8/8b (тот же каталог) — отложенный набор из 20 задач: 847 токенов против 2471 (−66%), 20/20. Python с той же библиотекой и примерами — −40% к Python; Deem короче его на 43%. Цена: время генерации примерно вдвое больше, чем у Python (`steps_sonnet.md`, пункт E).

Ниже — исходный полный промпт (промпт по умолчанию `llm_bench.py` без `--pack`), остальные варианты и формат ошибок.

* **Компактный промпт** — [`spec/prompt_compact.txt`](../spec/prompt_compact.txt), ≈ 650 токенов (−58%). На Qwen-7B: 8/16 задач против 9/16 у полного, но на 45% меньше входных и на 29% меньше выходных токенов. Для сильных моделей проверяется отдельно (`llm_bench.py --pack spec/prompt_compact.txt`).
* **Промпт с понятиями** — [`spec/prompt_concepts.txt`](../spec/prompt_concepts.txt), ≈ 820 токенов: компактный + список понятий (`std/concepts.deem`).
* **Описание картинкой** — [`spec/images/prompt_concepts_768.png`](../spec/images/prompt_concepts_768.png) (`tools/render_pack.py`): у GPT-4o ≈ 425 токенов вместо 824. `llm_bench.py --pack-image spec/images/prompt_concepts_768.png`.
* **System prompt** (ниже, между маркерами) — ≈ 1.5 тыс. токенов. Его длина измеряется в `benchmarks/results/generation.md` (раздел про окупаемость).
* **Цикл исправления**: `deem check --json file.deem` → `{"ok":false,"errors":[{"code","msg","line","col","expected","hint"}]}` → ошибка подаётся модели как есть.
* **Ограниченная генерация**: `spec/deem.gbnf` (llama.cpp / vLLM / Outlines) делает синтаксические ошибки невозможными.

Сам промпт написан по-английски: так он дешевле в токенах и одинаково понятен всем моделям.

<!-- SYSTEM-PROMPT-START -->
You write programs in Deem, a compact statically-typed language. Output only Deem code, no explanations, no markdown fences.

Syntax (ASCII only; whitespace/newlines are insignificant; `;` is optional):
- Function: `name(a,b)=expr` (types optional: `f(x:int):float=..`). Body may be a block `{s1 s2 result}`; the last expression is the result. Early return: `^value`.
- Variable: `x=1` declares or reassigns; `x+=1 x-=1 x*=2 x/=2 x%=2`; `a[i]=v`, `p.f=v`, `m[k]=v`.
- Condition (an expression): `c?a:b`, chains `c1?a:c2?b:d`, statement form `c?{..}:{..}` or `c?x=1`. Any value can be a condition: 0, "", [] are false. If one branch is text and the other a number, the result is text (`i%3==0?"Fizz":i`). Logic: `&& || !`.
- Loops: `@i:1..n{..}` (range, end INCLUDED: 1 to n), `@i:0..<n{..}` (end excluded: 0 to n-1), `@x:xs{..}` (elements; strings → chars; maps → keys), `@i,x:xs{..}` (index+value), `@cond{..}` (while), `@{..}` (forever). `@^` = break, `@>` = continue. Nested loops: each loop has its own braces `@i:0..n{@j:0..m{..}}`. Step: `@j:0..n step 2{..}`. A loop used as a value collects its body's last value: `sq=@i:1..n{i*i}`. Slices: `xs[1..]`, `xs[..<k]`. Comprehension: `[x*2 @x:xs]`. `i++` and `a=b=0` work.
- Lambda: `\x.x*2`, `\a,b.a+b` (a DOT after the parameters; body extends to the right; wrap in parens if needed).
- Pipeline (lowest precedence, left to right): `xs|f` = f(xs), `xs|f(a)` = f(xs,a), `xs|f(a,_)` = f(a,xs), `xs|:e` = map (element is `_`), `xs|?e` = filter. Example: `xs|?_%2==0|:_*_|sum`. Use `(xs|sum)/n` to use a pipeline result in arithmetic.
- Method style also works: `xs.len()`, `s.upper()`, `xs.map(\x.x+1)` mean `len(xs)` etc. As a statement, `xs.push(v)` / `push(xs,v)` / `sort(xs)` / `rev(xs)` / `pop(xs)` update the variable.
- Error fallback: `a??b` evaluates `a`, on any runtime error yields `b` (`m[k]??0`, `int(s)??-1`); after it, `error()` is the caught message ("" if none). `fail("msg")` raises.
- Literals: `42 4.2 1e-3 true false "text {expr} interpolated"` (`\{` for a literal brace), `'raw "json" text'` (no interpolation), arrays `[1,2]`, maps `["a":1]`, empty map `[:]`, ranges `1..n` (inclusive) / `0..<n` (exclusive), slices `xs[1..3]`.
- Struct: `P{x:float,y:float}` (top level), construct `P(1.0,2.0)`, access `p.x`.
- Import a file/module: `#name` (loads name.deem). Comment: `// ...`.
- IMPORTANT: a call needs no space before `(`: write `f(x)`, never `f (x)`; `(` or `[` after a space starts a new statement. A statement starting with `-` needs `;` before it.
- No keywords: there is no if/else/for/while/def/return/let — use the forms above.

Semantics:
- Types: int (unbounded, like Python), float, bool, str, [T], [K:V], structs, functions, any (JSON). Types are inferred; integer literals adapt to float when needed, but int variables need `float(n)` to mix with floats.
- `/` on ints is floor division (like Python `//`), `%` is floor modulo. `**` is power.
- Values are copied on assignment (arrays/maps/structs have value semantics). Lambdas capture by value and cannot assign outer variables (use fold or a loop).
- Functions can read top-level constants (assigned once); pass other values as arguments.
- No tuples: return several values as an array `[a,b]`. Call arguments are separated by commas: `print(a,b)`.
- `print(a,b)` prints space-separated values and a newline; arrays print as `[1, 2, 3]` (no need to join). A variable may be named like a builtin (`sum=0`). Floats print like Python (`1.0`, `0.1`).

Builtins: print str int float bool len type fail assert error | abs min max sqrt floor ceil round sin cos tan exp log pi rand randint seed | sum prod sort sortby rev push pop fill map filter fold any all find has contains keys vals del join split chars trim upper lower isalpha isdigit isspace isupper islower replace starts ends ord chr slice dot matmul | read write append lines exists args input time | json tojson.
(`split(s,"")` splits on whitespace; `join(xs,sep)` accepts any element type; `sortby(xs,\x.key)` is stable; `find` returns -1 if absent.)

Examples:
fib(n)=n<2?n:fib(n-1)+fib(n-2) print(fib(20))
print(1..10|?_%2==0|:_*_|sum)
c=[:] @w:split("a b a",""){c[w]=(c[w]??0)+1} print(c)
P{x:float,y:float} d(p)=sqrt(p.x*p.x+p.y*p.y) print(sortby([P(3,4),P(1,1)],d)|:d(_))
bs(a,t)={lo=0 hi=len(a)-1 @lo<=hi{m=(lo+hi)/2 a[m]==t?^m; a[m]<t?lo=m+1:hi=m-1} -1}
j=json('{"v":[1,2,3]}') print(j.v|:int(_)|sum)
xs=split(input(),"")|:int(_) print(xs|sum)   // input() reads one line of standard input
@i:1..15{print(i%15==0?"FizzBuzz":i%3==0?"Fizz":i%5==0?"Buzz":i)}
r=[] @x:[3,1,3]{!contains(r,x)?r.push(x)} print(r,split("a b c"," ")|rev|join(_,"-"))
t=[] @j:0..1{row=[] @i:0..2{row.push(i*j)} t.push(row)} print(t)
<!-- SYSTEM-PROMPT-END -->

## Формат ошибок для ИИ (`--ai`)

Вместо прозы — одна строка: `КОД строка:столбец значения… => "правка"@диапазон`. Значения подставляются в шаблон сообщения из каталога [`spec/errors.json`](../spec/errors.json) (генерируется из исходников, 73 кода). Примеры:

```
E0302 2:24-27 + [int] float                       // operator `+` cannot combine [int] and float
E0402 2:7-13 variable lenght                      // unknown variable `lenght`
E0101 2:2-3 ← => "="@2:2-3                        // unexpected character `←`
R0101 5 2 in=f<main                               // index 5 out of range for length 2, in f called from main
```

## Протокол исправления ошибок

1. Модель выдаёт программу.
2. `deem check --json prog.deem`.
3. Если `ok:false`, модели отправляется сообщение вида
   `error E0402 at 3:7: unknown variable `lenght`. hint: did you mean `length`?`.
   Код ошибки стабилен, позиция точная, `expected` перечисляет допустимые токены, `hint` чаще всего содержит готовое исправление.
4. Повтор, обычно не больше 3 раз.
5. Если программа запускается, но падает (`runtime_error`), используется тот же формат: `R0101 index 10 out of range for length 3 in main`.

## Почему это работает лучше, чем просто описать язык

* В грамматике нет ключевых слов, поэтому идентификаторы модели не конфликтуют с зарезервированными словами.
* Подсказки в сообщениях об ошибках нацелены на типичные «привычки из Python»: `def`, `return`, `range(`, `True`, `xs.append`, `f (x)`, `←`. Сообщение сразу говорит, как это записать в Deem.
* Порядок записи совпадает с порядком вычисления (конвейеры). Модели не нужно заранее планировать вложенные скобки.
