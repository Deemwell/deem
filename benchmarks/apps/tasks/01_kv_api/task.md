Write ONE self-contained program in a single file using only the language's standard library. It is started as `<runner> <file> <PORT>` and must serve HTTP on 127.0.0.1:PORT. All bodies are JSON unless stated; all state is in memory; responses are JSON with Content-Type application/json. Unknown routes return 404 {"error":"not found"}.

Task: key-value store REST API.
- PUT /kv/<key> with body {"value": <any JSON>} -> 201 if the key is new, 200 if it existed; response {"key": <key>, "value": <value>}. Body without "value" or not a JSON object -> 400 {"error":"bad request"}.
- GET /kv/<key> -> 200 {"key","value"}, or 404 {"error":"not found"}.
- DELETE /kv/<key> -> 204 with empty body, or 404 {"error":"not found"}.
- GET /kv -> 200 {"keys": [all keys sorted alphabetically], "count": <number of keys>}.
