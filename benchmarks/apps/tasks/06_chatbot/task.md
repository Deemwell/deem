Write ONE self-contained program in a single file using only the language's standard library. It is started as `<runner> <file>`, reads lines from standard input until EOF and writes replies to standard output, one reply line per input line (see below). Task: pizza-order chatbot, a state machine. Input is trimmed and compared case-insensitively. Every input line produces exactly one output line.

State idle (start):
- "order" -> prints `Size? (small/medium/large)`, goes to state size.
- "status" -> prints `Orders: <k>, revenue: $<R>` (k = completed orders, R = total revenue, integers).
- "quit" -> prints `Bye` and the program exits immediately (ignore the rest of stdin).
- anything else -> prints `I can only take orders. Type 'order'.`
State size: small/medium/large -> prints `Toppings? (comma separated or none)`, goes to toppings. Anything else -> prints `Please choose small, medium or large.` and stays.
State toppings: `none`, or a comma-separated list (items trimmed, lowercase) from cheese, ham, olives, mushrooms. If the first unknown item is X -> prints `Unknown topping: X` and stays. Valid -> prints `Confirm? (yes/no)`, goes to confirm.
State confirm: `yes` -> prints `Order placed: <size> pizza with <toppings joined by ", " in the given order, or "no toppings">. Total: $<price>`, completes the order, goes to idle. Price = small 8, medium 10, large 12, plus 1 per topping. `no` -> prints `Order cancelled.` and goes to idle. Anything else -> prints `Please answer yes or no.` and stays.
In states size, toppings and confirm the input `cancel` prints `Order cancelled.` and goes to idle (checked before the state's own rules). Empty lines are treated like any other unknown input.
