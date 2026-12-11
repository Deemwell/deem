# Чек-лист публикации v1

Внутренний документ. Ничего не удалялось и не переносилось: ниже только списки кандидатов. Публикация (push) выполняется только по явной команде.

## 0. Релиз 0.1.0: что сделано и что делает владелец

**Сделано (в репозитории):**
- Версия 0.1.0 в `[workspace.package]`; все четыре крейта берут её через `version.workspace = true`; `deem --version` печатает `deem 0.1.0` (строка зашита в `cli/src/main.rs`, при смене версии менять и её).
- `CHANGELOG.md` (Keep a Changelog, английский).
- `.github/workflows/ci.yml`: сборка и `cargo test --release --workspace` на windows/ubuntu/macos, кэш cargo, таймаут 90 минут (тест `programs` медленный), затем `deem test examples`.
- `.github/workflows/release.yml`: по тегу `v*` собирает `deem` для x86_64-pc-windows-msvc, x86_64-unknown-linux-gnu, aarch64-apple-darwin, x86_64-apple-darwin; пакует zip/tar.gz (бинарник, `std/`, `examples/`, README, обе лицензии, CHANGELOG); создаёт **черновик** релиза через softprops/action-gh-release.
- Что `deem` читает с диска при работе: только `std/*.deem` (ищется рядом с бинарником и в 4 родительских каталогах, либо переменная `DEEM_STD`). Промпты `spec/prompt_*.txt` вшиты в бинарник (`include_str!`), `synth_prior.txt` тоже. Поэтому в архив кладётся `std/`.
- Оба YAML-файла разобраны парсером PyYAML без ошибок (на самих раннерах GitHub не запускались).

**Риски на не-Windows (не проверялось, нет машины):**
1. `backend/src/loader.rs` (JIT, флаг `--jit`): ветка `cfg(unix)` использует `mmap` с флагами `MAP_PRIVATE|MAP_ANON` в значении Linux (`0x02|0x20`). На macOS `MAP_ANON = 0x1000`, вызов не сработает; на Apple Silicon нужен ещё `MAP_JIT`. Загрузчик понимает только x86-перемещения (`X86CallPCRel4`, `Abs8`), на aarch64 JIT не будет работать. JIT включается только флагом `--jit` и при ошибке даёт «jit unavailable»; значит, обычный `deem run` не страдает, но тесты с `--jit` на macOS могут падать.
2. `deem build` (Cranelift AOT) пишет объект и линкует через `rustc`; поддерживается как есть на Linux x86-64; на macOS/aarch64 вызовы и ABI заглушки (`aot_stub.rs`) не проверялись. `deem build --llvm` идёт через `rustc` и переносим больше.
3. `cli/tests/llvm.rs` собирает `*.exe` (на Linux/macOS суффикс просто часть имени, работает); в `cli/src/main.rs` выход по умолчанию `<имя>.exe`: на Unix лучше без суффикса (поправить в cli/src отдельно).
4. `cli/src/main.rs` команда `benchmark` вызывает `py -3.12` (лаунчер Windows); на Linux/macOS не работает, нужен `python3`.
5. `runtime/src/fasttls.rs`: ветка `cfg(windows)` с TLS-слотами, на остальных системах обычный `thread_local!` (должно работать).
6. Переводы строк: тесты сравнивают вывод с `.out`; на Windows CRLF заменяется. На Linux/macOS не должно мешать; при `core.autocrlf` в клоне проверить `.out` файлы.
7. Если тесты на macOS падают из-за пп. 1-2, пометить job macOS в `ci.yml` как `continue-on-error: true` или защитить такие тесты `#[cfg(windows)]` / `#[cfg(all(unix, target_arch = "x86_64"))]` (в этой ветке тесты не менялись, т.к. не проверить без машины).

8. Тест `programs` блокируется навсегда, если у процесса открыт stdin (какая-то программа из `tests/programs` читает ввод): запускать как `cargo test --release < /dev/null` (в PowerShell: `cmd /c "cargo test --release < NUL"`). На раннерах GitHub stdin не терминал, но если CI зависнет на этом тесте, добавить `< /dev/null` в шаг Test.

**Проверено локально (Windows, 11.12):** `cargo build --release` и `cargo test --release` (ai_tools 9, llvm 2, programs 6, repair 8, unit-тесты) зелёные; `programs` ~3 мин при закрытом stdin.

**Делает владелец:**
1. Решить п. 2 ниже (имя языка, `lab/`, результаты, почта в истории).
2. Создать репозиторий на GitHub (сначала приватный), поправить ссылку/URL при необходимости.
3. `git push` (в `main`/`master`); дождаться зелёного `ci`; при падениях на macOS/Linux смотреть риски выше.
4. Поставить тег и запушить: `git tag v0.1.0 && git push origin v0.1.0`; `release.yml` создаст черновик релиза с четырьмя архивами; проверить и опубликовать вручную.
5. После теста архивов (распаковать, `deem run -e 'print(1)'`, `deem run examples/hello.deem`) опубликовать релиз.

## 1. Что готово

- README.md переписан для v1 (результаты с ссылками на файлы, быстрый старт, ограничения, дорожная карта 13-19, лицензия).
- docs/USING_WITH_AI.md: полный пакет (рекомендуемый, с кэшем) и подбор R4 (экспериментальный), сниппет, цена запроса.
- LICENSE-MIT, LICENSE-APACHE (Copyright (c) 2026 deemwellproject); в `Cargo.toml` рабочего пространства `license = "MIT OR Apache-2.0"`, в четырёх крейтах `license.workspace = true`. `cargo metadata --no-deps` проходит.
- Документация языка, архитектуры, инструментов ИИ, каталог библиотеки, сборник рецептов, результаты бенчмарков (docs/, benchmarks/results/).
- Сборка и тесты: `cargo build --release`, `deem test examples` (23 примера проходят). Полный `cargo test --release` перед публикацией запустить заново.

## 2. Что исключить или проверить перед публикацией

Список кандидатов (проверено по `git ls-files` и `git grep`, на момент написания).

**Уже в .gitignore и не отслеживается git (в репозиторий не попадёт, но лежит в рабочей папке):**
- `lab/runs/`, `lab/lab.db`, `lab/lab.db-*`, `lab/logs/` (например `exp_115.log`), `lab/.window/`, `lab/__pycache__/`
- `.claude/worktrees/` (рабочие деревья агентов; `git worktree list` проверить и удалить лишние перед архивированием)
- `deem_bench_file.tmp` (4,1 МБ) и `deem_io_test.tmp` (0 байт) в корне; `*.tmp`
- `target/`, `*.deemb`, `*.o`, `__pycache__/`, `benchmarks/execution/bin`, `benchmarks/*_run.log`

**Отслеживается git, но, вероятно, не нужно в публичном репозитории:**
- `tests/programs/deem_io_test.tmp` (временный файл в отслеживаемых; проверить, нужен ли тесту; если нет, `git rm`, иначе переименовать)
- `lab/` целиком (43 отслеживаемых файла: `lab.pyw`, `labctl.py`, `server.py`, `seed.py`, `deem_lab.ico`, `static/index.html`, `steps/*.md`): внутренний инструмент и инструкции шагов для агентов на русском. Решить: оставить как есть, вынести в отдельный репозиторий или оставить только `lab/steps/` как историю экспериментов.
- Личные пути: в отслеживаемых файлах строка `C:\Users\HP\Desktop\Deem` найдена только в `lab/steps/README.md` (строка 3). Заменить на нейтральное «корень репозитория». В `README.md` и новых документах личных путей нет. Остальные файлы (JSON-результаты и т. п.) по `git grep` чисты; перепроверить перед пушем командой `git grep -n -E "Users.HP"`.
- `benchmarks/results/` (298 файлов в `benchmarks/`, 3,6 МБ в results): много промежуточных JSON; оставить итоговые (`final_run.*`, `execution.md`, `generation.md`, `errors_before_run*.json`, `cache_local.json`, файлы `developer_*final*`, `*step7*`), остальное можно не публиковать или положить в архив-релиз. Решение за владельцем.
- История git: проверить `git log` на упоминания личных данных; автор коммитов `deemwellproject`.
- Языки: часть документов на русском (HYPOTHESES, SPEED_D*, GAP_SEARCH, COST и др.). README и USING_WITH_AI на английском; решить, переводить ли остальные или пометить как «internal notes, Russian».

## 3. Предлагаемые добавления в .gitignore

```
# локальные/временные файлы
*.tmp
*.log
*.bak
.claude/
lab/runs/
lab/logs/
lab/lab.db*
lab/.window/
tests/programs/*.tmp
/benchmarks/results/*_scratch*
.vscode/
*.exe
*.pdb
Thumbs.db
```

(`*.tmp`, `lab/*`, `.claude/worktrees/` уже есть; новое: `*.log` глобально, `.claude/` целиком, `tests/programs/*.tmp`, `*.exe`, `*.pdb`.)

## 4. Переименование языка и CLI (сделано: AIX → Deem)

Язык переименован из рабочего имени AIX в **Deem**: бинарник `deem`, расширения `.deem` / `.deemb`, крейты `deem_*`, переменные `DEEM_*`. Подробности, замер промпт-пакетов и оставшиеся упоминания старого имени — в [RENAME.md](RENAME.md). Осталось проверить занятость имени `deem` (GitHub, crates.io, поиск) до первого пуша.

## 4а. Сделано при чистке (09.12)

- Удалены 8 рабочих деревьев агентов и их ветки (всё было слито в `ai-forms-fusion`); оставлено `agent-a5bdfd4a83be96a05` (в нём неотслеживаемая папка профилирования `prof/`, слито).
- `.gitignore`: добавлены `*.log`, `*.bak`, `*.pdb`, `*.exe`, `.claude/`, `lab/.window/`, `tests/programs/*.tmp`, `.vscode/`, `Thumbs.db`. Отслеживаемых файлов под этими правилами нет.
- Личные пути убраны: `lab/steps/README.md` («корень этого репозитория»), `lab/seed.py` (путь к памяти вычисляется из пути репозитория). `git grep "Users.HP"` по отслеживаемым файлам чист (кроме этого чек-листа).
- `tests/programs/deem_io_test.tmp` git не отслеживает (его создаёт тест `io.deem` при запуске) — пункт снят.
- Ключей API и паролей в отслеживаемых файлах нет (`git grep` по `sk-`, `api_key=`, `password=`).

**Осталось решить владельцу:**
1. **Почта в истории git.** Все 130 коммитов подписаны `deemwellproject <deemwellproject@gmail.com>`; при публикации почта станет видна. Варианты: оставить; или переписать историю на адрес GitHub вида `ID+deemwellproject@users.noreply.github.com` (переписывание истории — только по команде владельца); или опубликовать один свежий коммит без истории. Та же почта — в инструкции для агентов `lab/steps/README.md` (строка про коммиты).
2. **Ветка релиза:** работа идёт в `ai-forms-fusion`, основная ветка — `master`; перед публикацией слить в `master` или публиковать `ai-forms-fusion`.
3. **`lab/`** (внутренний инструмент, шаги на русском) и промежуточные результаты в `benchmarks/results/`.
4. **Имя языка** (п. 4).

## 5. Чек-лист перед публикацией

- [ ] Имя языка/CLI проверено на занятость (см. п. 4); решение принято до первого пуша.
- [ ] `git status` чистый; `git worktree list` без лишних деревьев.
- [x] `git grep -n -E "Users.HP"` пусто; поправлен `lab/steps/README.md`.
- [ ] Решено, что делать с `lab/` и промежуточными результатами benchmarks/results.
- [x] `tests/programs/deem_io_test.tmp` проверен (не отслеживается).
- [x] `.gitignore` дополнен (п. 3).
- [ ] `cargo build --release` и `cargo test --release` проходят на чистом клоне (`git clone` в пустую папку).
- [ ] Быстрый старт из README выполнен на чистом клоне: `deem run examples/hello.deem`, `deem test examples`.
- [ ] Числа в README сверены с файлами-источниками (каждая цифра имеет ссылку).
- [ ] LICENSE-MIT и LICENSE-APACHE в корне; `license` в Cargo.toml; `cargo metadata` проходит.
- [ ] Нет ключей API, токенов и паролей: `git grep -n -i -E "sk-|api[_-]?key|token|password"` просмотрен.
- [ ] Согласован текст честных ограничений (README, раздел Limitations).
- [ ] Явная команда владельца на `git push`; репозиторий сначала приватный.
