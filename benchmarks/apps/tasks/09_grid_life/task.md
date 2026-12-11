Write ONE self-contained program in a single file using only the language's standard library. It is started as `<runner> <file>`, reads from standard input and prints the result. Task: Conway's Game of Life on a finite grid (cells outside the grid are dead; no wrapping).
Input: first line `R C G` (rows, columns, generations); then R lines of C characters, `#` = alive, `.` = dead.
Rules per generation: a live cell with 2 or 3 live neighbours (8-neighbourhood) survives; a dead cell with exactly 3 live neighbours becomes alive; all other cells are dead.
Output: the grid after G generations (R lines of C characters), then a line `alive: <number of live cells>`.
