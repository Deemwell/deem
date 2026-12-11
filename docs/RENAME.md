# Переименование AIX → Deem

Рабочее имя языка AIX заменено на **Deem** перед публичным релизом.

## Что изменено

- Проза (docs, README, CHANGELOG, комментарии, справка и сообщения об ошибках, промпт-пакеты `spec/prompt_*.txt`, заголовки `std/*.deem`, примеры): AIX → Deem.
- CLI: `aix` → `deem` (`[[bin]]`, CI, release, архивы `deem-<версия>-<target>`).
- Файлы: `.aix` → `.deem`, `.aixb` → `.deemb` (магия бинарного формата `AIXB` → `DEEM`, бандла `AIXBNDL1` → `DEEMBND1`), `spec/aix.ebnf|gbnf` → `spec/deem.*`, `tools/py2aix.py` → `tools/py2deem.py`, `tools/vscode-aix` → `tools/vscode-deem`. Переименовано 142 отслеживаемых файла (`git mv`), изменено 187 файлов.
- Крейты: `deem_compiler`, `deem_runtime`, `deem_backend`, `deem-cli`; встроенные `aix__*` → `deem__*`; переменные `AIX_*` → `DEEM_*`.
- Адрес репозитория: https://github.com/Deemwell/deem. Коды ошибок и LICENSE не менялись.

## Что осталось от старого имени (намеренно)

- `lab/` и `benchmarks/results/` не переписывались: старые результаты лежат под именами `developer_*_batch_aix*.json`, в записях `"lang": "aix"`. Читающие их скрипты (`benchmarks/developer/legacy.py`) ищут и новое имя `*_batch_deem*.json`, и старое. Новые прогоны пишут `*_batch_deem.json`.
- `--lang aix` (и `--langs aix,...`) в `batch_eval.py`, `llm_bench.py`, `errors_before_run.py` принимается как синоним `deem`.
- Ссылки на исторические файлы результатов в README и docs сохранили имена `*_batch_aix.json`.
- Строка в CHANGELOG 0.1.0 («formerly AIX»).

## Замер промпт-пакетов

Токены (tiktoken) до и после переименования:

| файл | o200k_base до → после | cl100k_base до → после | символов до → после |
|---|---|---|---|
| `spec/prompt_step9_gap.txt` | 1692 → 1692 | 1695 → 1695 | 4810 → 4812 |
| `spec/prompt_core300_gap.txt` | 326 → 326 | 325 → 325 | 902 → 904 |

Размер промптов в токенах не изменился, цифры в документах остаются верными.
