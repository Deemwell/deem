Write ONE self-contained program in a single file using only the language's standard library. It is started as `<runner> <file> <PORT>` and must serve HTTP on 127.0.0.1:PORT. All bodies are JSON unless stated; all state is in memory; responses are JSON with Content-Type application/json. Unknown routes return 404 {"error":"not found"}.

Task: expression evaluation service (a parser behind an API).
- POST /eval body {"expr": <string>} -> 200 {"result": <number>}. Grammar: numbers (integers and decimals like 2.5), variables (letters/underscore names), binary + - * / with usual precedence and left associativity, parentheses, unary minus (e.g. -4, -(2+3), 2*-3). Whitespace is ignored. Integral results may be returned as integers or floats.
  Errors: syntax error (empty expression, trailing tokens, unbalanced parentheses, missing/non-string "expr", unknown characters) -> 400 {"error":"syntax"}; division by zero -> 422 {"error":"division by zero"}; unknown variable -> 422 {"error":"unknown variable"}. Syntax is checked before evaluation.
- POST /vars/<name> body {"value": <number>} -> 200 {"name","value"}; non-number value (or boolean) -> 400 {"error":"bad value"}. Variables persist across requests and can be overwritten.
- GET /history -> 200 list of the last 5 successful evaluations as {"expr": <as sent>, "result": <number>}, oldest first. Failed evaluations are not recorded.
