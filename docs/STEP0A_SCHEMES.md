# Шаг 0а: разметка 80 задач по схемам (P1) и пересечения подзадач (P2)

Дата: 23.11.2026. Прогона моделей нет, только анализ. Данные: условия задач (`tasks40.py`, `tasks_fresh.py`, `tasks_indep.py`), итоговый прогон Sonnet (`developer_<suite>_final_sonnet_*`). Токены — o200k. У pymax вычтена строка `from pylib import *` (5 токенов), чтобы сравнивать только решение.

Скрипты: `lab/runs/0a/collect.py` → `label.py` (ручная разметка) → `analyze.py` → `schemes.json`, `summary.json`.

## Словарь схем (14)

| схема | параметры | задач |
|---|---|---|
| MAP | поэлементное преобразование: разбор ввода, функция над элементом, форма вывода | 9 |
| FOLD | свёртка/скан: начальное значение, операция, (окно) | 9 |
| COUNT | группировка и подсчёт: ключ, порядок, отбор top-k, правило ничьей | 7 |
| SORTSEL | сортировка по ключу и отбор: ключ, направление, позиция, значение «нет» | 5 |
| SEARCH | поиск/перебор: пространство, условие, что вывести, значение «нет» | 5 |
| GRAPH | граф/сетка: разбор рёбер или сетки, алгоритм (topo, компоненты, области), вывод | 3 |
| DP | динамика: состояние, переход, база, ответ (или готовое слово библиотеки) | 7 |
| GREEDY | жадный выбор: структура (куча), шаг, условие остановки | 1 |
| SIM | моделирование шагов: состояние, шаг, условие остановки, ответ | 7 |
| PARSE | разбор текста/выражений: лексемы, правила, кодек | 4 |
| COMB | комбинаторика: биномы, дроби, формулы суммирования | 3 |
| NUM | числа: делители, простые, системы счисления, цифры, предикат yes/no | 14 |
| MATRIX | матрица: разбор, операция (транспонирование, поворот, спираль), печать | 3 |
| NONE | не укладывается (календарь/даты, литеральная таблица) | 3 |

## Итоги

| набор | задач | покрыто схемами | медиана параметров, ток. | лучший Python | Deem | граница P1 | выигрыш P1 к лучшему Python | P2: сэкономлено на проверочной половине |
|---|---|---|---|---|---|---|---|---|
| 40 | 40 | 40 (100%) | 9.0 | 916 | 823 | 377 | 59% | 72 из 465 (16%) |
| fresh | 20 | 19 (95%) | 14 | 872 | 857 | 269 | 69% | 37 из 467 (8%) |
| indep | 20 | 18 (90%) | 18.5 | 1366 | 1711 | 480 | 65% | 12 из 914 (1%) |
| all | 80 | 77 (96%) | 11 | 3154 | 3391 | 1126 | 64% | 121 из 1846 (7%) |

**Как считалась граница P1.** Для каждой задачи записаны минимальные параметры схемы (разбор ввода, меняющееся ядро, форма вывода) в сжатой псевдозаписи, плюс 2 токена на имя схемы. Это **оптимистичная** граница: запись не исполнима и опускает всё, что «подразумевается» (неявный разбор `ints`, неявная печать, `?yes/no`). Реальная исполнимая форма будет длиннее; насколько — покажет только рукав.

**Как считалась граница P2.** Для задач проверочной половины считается, сколько токенов лучшего Python ушло на подзадачи, которые (а) встречаются в обучающей половине того же набора и (б) ещё **не** являются одним словом библиотеки (`collatz`, разбор сетки и рёбер, `argmax` с ничьей, значение «none», `yes/no`, скан, окна, печать сетки). Такая подзадача заменяется одним словом.

## Выводы
1. **P1 — идём дальше (testing).** Схемы покрывают 77 из 80 задач (96%), медиана параметров — 11 токенов. Оптимистичная граница — 1126 токенов против 3154 у лучшего Python (−64%) и 3391 у Deem. Порог 15% пройден с большим запасом даже с учётом того, что исполнимая запись будет в 1,5–2 раза длиннее псевдозаписи. Основной выигрыш — неявные ввод/вывод и итерация (MAP/FOLD/COUNT/NUM — 39 задач), а не редкие схемы (GRAPH/DP/PARSE — 14 задач уже решаются одним словом библиотеки).
2. **P2 — отклонена как отдельный рукав (refuted).** Слова из обучающей половины экономят лишь 7% на проверочной (15% на suite 40, 8% на fresh, 1% на indep): библиотека pymax уже содержит почти все общие подзадачи. Оставшиеся полезные слова (`collatz`, `argmax` с ничьей, разбор сетки/рёбер, значение «none») дешевле добавить в библиотеку, чем строить механизм роста языка.
3. Не укладываются в схемы 3 задачи: даты/календарь (`day_of_week`, `calendar_month`) и литеральная таблица (`damm_algorithm`) — это вопрос библиотеки, а не схем.

## Таблица 80 задач
| набор | половина | задача | схема | параметры | ток. схемы | лучший Python | Deem | P2 сэкономлено | общие подзадачи |
|---|---|---|---|---|---|---|---|---|---|
| 40 | dev | reverse_words | MAP | `w \| rev` | 5 | 9 | 4 | 0 | split_words |
| 40 | test | vowel_count | MAP | `w each: w, count(lower in "aeiou")` | 14 | 22 | 19 | 0 | split_words, count_pred |
| 40 | dev | palindrome | NUM | `lower: =rev ?yes/no` | 9 | 20 | 10 | 0 | yesno |
| 40 | test | caesar | MAP | `k,t: caesar t k` | 9 | 17 | 20 | 0 | split_head, caesar |
| 40 | dev | most_common_letter | COUNT | `letters lower \| top1 tie=min` | 9 | 35 | 32 | 0 | freq, argmax_tie |
| 40 | test | capitalize | MAP | `w \| cap` | 5 | 16 | 14 | 0 | split_words |
| 40 | dev | rle | FOLD | `rle \| c+n` | 7 | 17 | 17 | 0 | rle |
| 40 | test | longest_word | SORTSEL | `w \| max len` | 6 | 9 | 8 | 0 | split_words, argmax |
| 40 | dev | anagram | NUM | `a,b lower: sort a=sort b ?yes/no` | 14 | 23 | 19 | 0 | yesno, sort |
| 40 | test | unique_chars | MAP | `chars \| uniq` | 5 | 7 | 7 | 0 | uniq |
| 40 | dev | fizzbuzz | MAP | `1..n: Fizz%3 Buzz%5 or i` | 15 | 35 | 38 | 0 | range |
| 40 | test | gcd_lcm | NUM | `a b: gcd, lcm` | 9 | 20 | 15 | 0 | ints |
| 40 | dev | digit_sum | NUM | `n: sum digits` | 6 | 8 | 7 | 0 | digits |
| 40 | test | fib_n | SIM | `n: a,b=0,1 -> b,a+b ; a` | 16 | 24 | 5 | 0 | iterate |
| 40 | dev | binary | NUM | `n: base 2` | 7 | 8 | 7 | 0 | base |
| 40 | test | perfect_numbers | NUM | `2..n if sum div=2i \| none` | 13 | 31 | 44 | 0 | divisors, none_default |
| 40 | dev | collatz_steps | SIM | `n until 1: even n/2 else 3n+1 ; steps` | 19 | 39 | 34 | 0 | collatz |
| 40 | test | is_prime | NUM | `n: prime ?yes/no` | 8 | 14 | 11 | 8 | isprime, yesno |
| 40 | dev | count_primes | NUM | `primes<=n: len, last` | 10 | 15 | 16 | 0 | primes |
| 40 | test | collatz_longest | SIM | `1..n argmax collatz steps: i, steps` | 14 | 61 | 65 | 41 | collatz, argmax |
| 40 | dev | sum_sq_mod | FOLD | `0..n-1 sum i*i%7` | 12 | 14 | 15 | 0 | range |
| 40 | test | two_sum | SEARCH | `t,*a: first pair i<j a[i]+a[j]=t \| none` | 20 | 54 | 50 | 0 | ints, pairs, none_default |
| 40 | dev | dedupe | MAP | `w \| uniq` | 5 | 7 | 3 | 0 | uniq |
| 40 | test | second_largest | SORTSEL | `ints set sort desc [1] \| none` | 11 | 24 | 18 | 0 | ints, none_default |
| 40 | dev | rotate | MAP | `k,*a: rotr k` | 9 | 38 | 22 | 0 | ints, split_head |
| 40 | test | max_subarray | DP | `ints: maxsub` | 6 | 11 | 4 | 0 | ints |
| 40 | dev | prefix_sums | FOLD | `ints scan +` | 5 | 30 | 16 | 0 | ints, scan |
| 40 | test | merge_sorted | SORTSEL | `ints sort` | 4 | 7 | 19 | 0 | ints, sort |
| 40 | dev | moving_avg | FOLD | `k,*a: windows k sum//k` | 11 | 32 | 17 | 0 | ints, windows |
| 40 | test | binary_search | SEARCH | `t,*a: index t \| -1` | 11 | 23 | 30 | 0 | ints, index |
| 40 | dev | transpose | MATRIX | `rows ";" words: transpose` | 7 | 27 | 25 | 0 | grid_parse, transpose |
| 40 | test | row_sums | MAP | `rows ";" ints: sum` | 7 | 18 | 14 | 12 | grid_parse |
| 40 | dev | word_freq | COUNT | `w top3: k c` | 8 | 20 | 38 | 0 | freq, topk |
| 40 | test | group_first_letter | COUNT | `w first, sorted: k:c` | 9 | 30 | 31 | 0 | freq, sorted_keys |
| 40 | dev | median | SORTSEL | `ints sort: median//` | 7 | 40 | 25 | 0 | ints, sort |
| 40 | test | mode | COUNT | `ints top1 tie=min` | 7 | 22 | 24 | 11 | ints, freq, argmax_tie |
| 40 | dev | sort_by_len | SORTSEL | `w sort (len,w)` | 8 | 16 | 10 | 0 | split_words, sort_key |
| 40 | test | histogram | COUNT | `ints key x//10*10 sorted: k:c` | 13 | 32 | 33 | 0 | ints, freq, sorted_keys |
| 40 | dev | range_stats | FOLD | `ints: min max sum` | 7 | 18 | 9 | 0 | ints |
| 40 | test | dot_product | FOLD | `a\|b ints: sum a*b` | 10 | 23 | 28 | 0 | ints, zip |
| fresh | dev | rle_codec | PARSE | `c,t: enc rle c+n \| dec (char)(num) repeat` | 18 | 56 | 56 | 0 | rle, split_head |
| fresh | test | edit_distance | DP | `a b: edit` | 6 | 11 | 9 | 0 | dp_lib |
| fresh | dev | lis_len | DP | `ints: lis` | 5 | 11 | 3 | 0 | ints, dp_lib |
| fresh | test | coin_ways | DP | `a\|coins: ways` | 7 | 20 | 9 | 0 | ints, dp_lib |
| fresh | dev | task_order | GRAPH | `edges "," ">": topo \| cycle` | 9 | 30 | 19 | 0 | edges_parse, topo, none_default |
| fresh | test | friend_groups | GRAPH | `n\|edges "-": comps 1..n: count, maxlen` | 17 | 47 | 45 | 13 | edges_parse, comps |
| fresh | dev | spiral | MATRIX | `grid ints: spiral` | 6 | 20 | 11 | 0 | grid_parse |
| fresh | test | rotate_matrix | MATRIX | `k\|grid ints: rot90 k%4 ; rows` | 14 | 53 | 50 | 12 | grid_parse, grid_print |
| fresh | dev | rpn_eval | PARSE | `rpn` | 4 | 5 | 4 | 0 | rpn |
| fresh | test | day_of_week | NONE | `date y-m-d: weekday name` | 9 | 19 | 86 | 0 | date |
| fresh | dev | islands | GRAPH | `grid ";": regions "1": count, maxlen\|0` | 15 | 24 | 30 | 0 | grid_parse, regions |
| fresh | test | ranges | COUNT | `ints ",": group a[i]-i: l-r \| l` | 15 | 57 | 78 | 0 | ints, groupby |
| fresh | dev | tictactoe | SEARCH | `grid 3: lines(rows cols diags) XXX->X OOO->O no "."->draw else none` | 25 | 96 | 87 | 0 | grid_parse, lines |
| fresh | test | bowling | SIM | `ints 10 frames: strike 10+a1+a2 i+1 \| a0+a1+(spare a2) i+2 ; total` | 33 | 84 | 75 | 0 | ints |
| fresh | dev | stock_profit | FOLD | `ints scan min: max(x-min,0)` | 12 | 30 | 27 | 0 | ints, scan |
| fresh | test | meeting_rooms | FOLD | `ivals "," "-": max over starts count a<=t<b` | 14 | 36 | 37 | 0 | ivals |
| fresh | dev | determinant | NUM | `grid ints: det` | 6 | 18 | 10 | 0 | grid_parse |
| fresh | test | path_sum | DP | `grid ints: dp[i][j]+=max(up,left) ; last` | 16 | 77 | 106 | 12 | grid_parse, dp_grid |
| fresh | dev | change_coins | DP | `a\|coins: mincoins + path \| impossible` | 12 | 115 | 57 | 0 | ints, dp_lib, none_default |
| fresh | test | caesar_crack | COUNT | `lower top1 tie=min -> shift to e; caesar -d` | 16 | 63 | 58 | 0 | freq, argmax_tie, caesar |
| indep | dev | a_plus_b | FOLD | `ints sum` | 4 | 8 | 3 | 0 | ints |
| indep | test | aks_test | COMB | `p: c=binom(p,k)(-1)^k ; all inner %p ?prime/composite` | 24 | 52 | 54 | 0 | binom |
| indep | dev | attractive_numbers | NUM | `1..n if prime(sum exps factors)` | 12 | 31 | 27 | 0 | factors, isprime |
| indep | test | bernstein_basis | COMB | `a: k in 0..n sum frac binom(k,i)/binom(n,i)*a[i]` | 25 | 54 | 93 | 0 | binom, frac |
| indep | dev | calendar_month | NONE | `y m: month calendar Mo..Su` | 10 | 53 | 160 | 0 | date |
| indep | test | lexical_analyzer | PARSE | `tokens: ident(kw if/while/print) int op string error` | 17 | 128 | 269 | 0 | tokenize |
| indep | dev | count_octal | NUM | `0..n base 8` | 8 | 18 | 27 | 0 | base |
| indep | test | damm_algorithm | NONE | `table10x10 literal; fold i=t[i][d]; ==0 ?valid/invalid` | 21 | 85 | 82 | 0 | yesno |
| indep | dev | unique_chars | SEARCH | `s: first j c in s[:j]: c, first idx, j \| unique` | 20 | 36 | 44 | 0 | none_default |
| indep | test | egyptian_division | SIM | `a b: doubling table; greedy from top: q, a-s` | 16 | 74 | 82 | 6 | iterate |
| indep | dev | faulhaber_formula | COMB | `p: bernoulli B (B1=1/2); coefs binom(p+1,j)B_j/(p+1)` | 32 | 93 | 116 | 0 | binom, frac |
| indep | test | line_intersection | NUM | `8 floats: det formula \| parallel, %.2f` | 13 | 88 | 186 | 0 | floats |
| indep | dev | forward_difference | SIM | `k\|ints: k times diffs` | 10 | 40 | 41 | 0 | ints, iterate |
| indep | test | gstrans | PARSE | `enc/dec GSTrans escape rules (\|x, \|!, \|?, \|", \|\|)` | 21 | 205 | 195 | 0 | split_head, codec |
| indep | dev | inconsummate_numbers | SEARCH | `first k m: no s with digitsum(m*s)=s, s<=9*(len+3)` | 24 | 59 | 50 | 0 | digits |
| indep | test | jacobsthal_numbers | SIM | `kind n: a,b -> b,b+2a ; lucas/oblong/primes variants` | 22 | 75 | 68 | 6 | iterate, isprime |
| indep | dev | last_list_item | GREEDY | `heap: pop2 push sum until 1` | 11 | 50 | 40 | 0 | ints, heap |
| indep | test | long_primes | NUM | `primes<=n: ord 10 mod p = p-1` | 16 | 50 | 52 | 0 | primes, factors |
| indep | dev | lucas_lehmer | NUM | `primes p<=n: s=4 ; p-2 times s*s-2 % 2^p-1 ; s=0 or p=2` | 35 | 64 | 39 | 0 | primes, iterate |
| indep | test | matrix_chain | DP | `dims: c[i][j]=min_k c[i][k]+c[k+1][j]+d..; c[1][n]` | 32 | 103 | 83 | 0 | ints, dp_interval |
