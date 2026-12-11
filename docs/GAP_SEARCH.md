# Чего не хватает Deem: задачи, где Python короче (эксперимент #156)

Шаг аналитический, без прогонов моделей. Данные — готовые файлы `benchmarks/results/developer_{40,fresh,indep}_*_batch_{deem,python}.json`, код первой попытки (`codes[0]`), токены — тот же счётчик, что в `batch_eval.py` (tiktoken o200k).

## Как сравнивали
Для каждой задачи и модели: лучший Deem-рукав (min по токенам среди `final_<модель>`, `step4_r2` для Sonnet, `step6_r2_opus` для Opus) против лучшего Python-рукава (`final_<модель>_pystyle`, `final_<модель>_pymax`).

| набор, модель | задач | Deem (лучший по задаче) | Python (лучший по задаче) |
|---|---|---|---|
| 40, Sonnet | 40 | 772 | 912 |
| 40, Opus | 40 | 749 | 1027 |
| fresh, Sonnet | 20 | 829 | 932 |
| fresh, Opus | 20 | 887 | 994 |
| indep, Sonnet | 20 | 1628 | 1339 |
| indep, Opus (только final) | 20 | 1747 | 1413 |

Ячеек «Deem длиннее Python»: 40, суммарный разрыв 1092 токена; 10 ячеек дают 896 из них (82%). Почти весь разрыв — indep и две задачи fresh.

## Причины (по программам)
1. **Нет функции библиотеки** — 9 ячеек, ~790 токенов разрыва: регулярные выражения (lexical_analyzer ×2, rle_codec), даты (day_of_week ×2, calendar_month ×2), форматирование дробных (line_intersection ×2), точные дроби (faulhaber_formula, bernstein_basis ×2). Python берёт `re`, `datetime`/`calendar`, `f"{x:.2f}"`, `fractions.Fraction`; Deem пишет формулу Зеллера, посимвольный разбор, округление через целые, свою пару [числитель, знаменатель] с gcd.
2. **Функция в языке есть, но не названа в промпте** — 4 ячейки: `x**y` (lucas_lehmer: цикл удвоения), `find(xs,x)` (binary_search, unique_chars), `vals(m)` (ranges). Компилятор их знает (`compiler/src/builtins.rs`, `lexer.rs`), в `prompt_step9.txt`/`prompt_core300` их нет.
3. **Функция есть и в промпте, но модель её не взяла** — 7 ячеек: word_freq ×2 (модель копирует пример №1 промпта — это ровно решение задачи через `sortby(keys(c),..)`, а не `freq`/`top`), mode ×2 (есть `mode`), count_octal (есть `base`), perfect_numbers (есть `divisors`), merge_sorted (`ints(line)` сразу).
4. **Неудачный алгоритм** — last_list_item (сумма — инвариант, Python заметил), egyptian_division (у Python битовый цикл, итог — просто `a/b, a%b`), path_sum ×2 (Python гоняет DP по строке на месте). Языком не лечится.
5. **Лишний шаблонный код (ввод/вывод)** — не найден: здесь Deem везде короче (готовые `nums`/`ws`/`line`, вывод последним значением).

## Переписанные программы (замер)
Каждая программа переписана вручную с предложением; там, где функция уже есть в языке, программа прогнана на тестах задачи (`deem.exe`, те же тесты, что в `batch_eval.py`) — все прошли. Для новых функций — только счётчик токенов.

| задача (набор, модель) | было Deem | Python | стало | экономия | предложение | тесты |
|---|---|---|---|---|---|---|
| lexical_analyzer (indep, Opus) | 299 | 149 | 117 | −182 | `refind` | — |
| lexical_analyzer (indep, Sonnet) | 261 | 133 | 117 | −144 | `refind` | — |
| rle_codec (fresh, Opus) | 70 | 61 | 50 | −20 | `refind` | — |
| calendar_month (indep, Opus) | 163 | 54 | 46 | −117 | `monthgrid` | — |
| calendar_month (indep, Sonnet) | 160 | 56 | 46 | −114 | `monthgrid` (с `"{d:2}"` — 40) | — |
| day_of_week (fresh, Sonnet) | 86 | 19 | 18 | −68 | `dayname(y,m,d)` | — |
| day_of_week (fresh, Opus) | 83 | 26 | 18 | −65 | `dayname(y,m,d)` | — |
| line_intersection (indep, Sonnet) | 183 | 82 | 68 | −115 | `fmtf(x,2)` (`"{x:.2f}"` — 70) | — |
| line_intersection (indep, Opus) | 163 | 130 | 119 | −44 | `fmtf(x,2)` | — |
| faulhaber_formula (indep, Opus) | 169 | 90 | 74 | −95 | `frac` | — |
| bernstein_basis (indep, Sonnet) | 74 | 59 | 39 | −35 | `frac` | — |
| bernstein_basis (indep, Opus) | 75 | 60 | 39 | −36 | `frac` | — |
| binary_search (40, Sonnet) | 27 | 23 | 9 | −18 | `find` в ядре | прошла |
| lucas_lehmer (indep, Opus) | 63 | 57 | 49 | −14 | `**` в ядре | прошла |
| unique_chars (indep, Sonnet) | 44 | 33 | 38 | −6 | `find` в ядре | прошла |
| ranges (fresh, Sonnet) | 72 | 62 | 43 | −29 | `find`, `vals` + `groupby` | прошла |
| word_freq (40, Sonnet и Opus) | 35 | 24–25 | 18 | −17 ×2 | пример №1 через `freq`/`top` | прошла |
| mode (40, Sonnet и Opus) | 24 | 18–22 | 3 | −21 ×2 | `mode(nums)` | прошла |
| count_octal (indep, Opus) | 29 | 18 | 15 | −14 | `base(k,8)` | прошла |
| perfect_numbers (40, Sonnet) | 41 | 32 | 28 | −13 | `divisors` | прошла |
| merge_sorted (40, Sonnet) | 16 | 12 | 5 | −11 | `sort(ints(line))` | прошла |
| last_list_item (indep, Opus) | 34 | 8 | 3 | −31 | алгоритм (`sum(nums)`) | прошла |
| egyptian_division (indep, Sonnet) | 77 | 51 | 10 | −67 | алгоритм (`[a/b,a%b]`) | прошла |

Новые формы (для проверки исполнителями шагов): `dayname(...)`: `y,m,d=parts(line,"-")|:int dayname(y,m,d)`; календарь: `y,m=nums ["Mo Tu We Th Fr Sa Su"]+[join(w|:\d.d<1?"  ":d<10?" {d}":"{d}"," ") @w:monthgrid(y,m)]`; Бернштейн: `a=nums n=len(a)-1 [sum([frac(binom(k,i),binom(n,i))*a[i] @i:0..k]) @k:0..n]`; Фаульхабер: `p=nums[0] B=[frac(1)] @m:1..p{B.push(-sum([binom(m+1,k)*B[k] @k:0..<m])/(m+1))} [binom(p+1,j)*B[j]*(-1)**j/(p+1) @j:0..p]`.

## Итог: предложение → задачи → экономия → риск

| # | предложение (строка для ядра) | задачи | экономия кода (замер на переписанных) | риск | шаг |
|---|---|---|---|---|---|
| 1 | `refind(s,re)->[[всё,g1,g2..]]` (все совпадения с группами) | lexical_analyzer ×2, rle_codec | −346 | средний: движок регулярок в рантайме | уже в #157 (7lib_gaps) |
| 2 | даты: `monthgrid(y,m)->[[d]]` (0 — пусто, с понедельника) | calendar_month ×2 | −231 | низкий (библиотека на Deem) | `monthgrid` в #157 |
| 3 | даты: `weekday(y,m,d)` (0=пн) `dayname(y,m,d)` `mdays(y,m)`; строка: `dates weekday(y,m,d) (0=Monday) dayname(y,m,d) mdays(y,m) monthgrid(y,m)` | day_of_week ×2 | −133 | низкий; +~25 токенов промпта (в R2 — только при подборе) | **новый: 7gap_dates** |
| 4 | `frac(a,b)` точная дробь: `+ - * /` с целыми, печать `3/4` или `2` | faulhaber_formula, bernstein_basis ×2 | −166 | высокий: новый тип в типизаторе и рантайме | **новый: 7gap_frac** |
| 5 | `fmtf(x,n)` (и/или `"{x:.2f}"` в интерполяции) | line_intersection ×2 | −159 (`"{x:.2f}"` даёт +2 к `fmtf`) | низкий | уже в #157 |
| 6 | ядро: назвать имеющееся `x**y find(xs,x) (-1 if absent) vals(m) prod round any all starts ends` (34 токена) + пример №1 заменить на `c=freq(ws) [[k,c[k]] @k:top(c,3)]` (−17 токенов промпта) + ключевые слова подбора R2 | binary_search, lucas_lehmer, unique_chars, ranges, word_freq ×2, mode ×2, count_octal, perfect_numbers, merge_sorted | −181 (−67 «назвать имеющееся», −114 «взять библиотеку») | средний: часть задач из suite 40 — подгонка; судить по fresh/indep; +17 токенов промпта на задачу | **новый: 7gap_core** |
| 7 | алгоритм (инварианты, закрытые формулы) | last_list_item, egyptian_division, path_sum ×2 | −98 на двух переписанных | высокий: правила «как думать» в шаге 6 отвергнуты (57/60 против 58/60) | не предлагается |
| — | формат `"{d:2}"` в интерполяции | calendar_month | −6 сверх `monthgrid` | низкий | при случае в #157 |

Сумма замеренной экономии по пунктам 1–6: ~1216 токенов на 23 ячейках — больше всего разрыва (1092 на 40 ячейках): переписанные программы на этих задачах короче и Python, так что с этими функциями Deem стал бы не длиннее Python и на indep. Оценка верхняя: модель должна сама выбрать функцию (на 7 ячейках п. 6 она не выбрала уже имеющиеся).

## Что дальше
Три новых шага конвейера (п. 3, 4, 6; п. 1, 2, 5 уже идут в #157):
- `lab/steps/7gap_core.md` — ядро и подбор: назвать имеющиеся функции, заменить пример №1; Sonnet, suite 40, затем fresh/indep по правилу отсева.
- `lab/steps/7gap_dates.md` — `weekday`, `dayname`, `mdays` (рядом с `monthgrid` из #157).
- `lab/steps/7gap_frac.md` — тип `frac`; если тип слишком дорог — записать вопрос с оценкой.
Проверка шагов дат и дробей — общим прогоном с #157 (R2 на indep, Sonnet), не отдельными.

## Шаг #162: точные дроби (frac) — итог инженерной части

**Тип с операторами `+ - * /` не делался.** Оценка: в типизаторе арифметика (`Cons::Arith`/`Cons::Add`, `binop_at`) знает только int/float/str/array; для `frac` нужны новый вариант `Type`, правила смешивания с int (`frac*int`, `int/frac`) в отложенных ограничениях, `sum`/`prod` по массиву дробей, печать (`join`, интерполяция, `print`), сравнения (`Cons::Ord`), затем `lower.rs` (выбор операции по типу), IR/оптимизатор (`opt/`), рантайм (пара i64 с gcd, переполнение) и `binfmt.rs`. Порядка 8-10 мест в 6 файлах и риск регрессий в типизации числовых литералов (`fresh_num`); по п. 3 шага не делаем.

**Вариант-библиотека на парах `[p,q]`** (в `std/concepts.deem`, Rust не менялся): `frac(a,b)` (сокращённая пара, q>0; целое n это `[n,1]`), `fadd(x,y) fsub fmul fdiv`, `fsum(xs)`, `fstr(x)` (`"3/4"`, `"-1/2"`, `"2"`). Сверка с `fractions.Fraction`: `tests/programs/frac.deem` (числа Бернулли B0..B20, смешанные и отрицательные случаи).

Замер токенов (o200k_base, код ответа):

| задача | было Deem | с оператором (оценка) | с парами |
|---|---|---|---|
| bernstein_basis | 74 / 75 | 39 | 51 |
| faulhaber_formula | 169 | 74 | 105 |

Программы: `a=nums n=len(a)-1 join([fstr(fsum([fmul(frac(binom(k,i),binom(n,i)),[a[i],1]) @i:0..k])) @k:0..n]," ")` и `p=nums[0] B=[frac(1,1)] @m:1..p{B.push(fdiv(fsub([0,1],fsum([fmul([binom(m+1,k),1],B[k]) @k:0..<m])),[m+1,1]))} join([fstr(fdiv(fmul([binom(p+1,j)*(-1)**j,1],B[j]),[p+1,1])) @j:0..p]," ")`. Экономия на трёх ячейках: -23, -24, -64 = -111 токенов (против -166 с оператором, около 2/3 выгоды без правок компилятора). Строка в `spec/prompt_step9.txt` и `prompt_step9_gap.txt` (Library) и ключевые слова в `retrieve.py` добавлены; проверка моделями вместе с #157.
