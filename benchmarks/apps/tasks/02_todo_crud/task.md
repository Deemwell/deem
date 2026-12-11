Write ONE self-contained program in a single file using only the language's standard library. It is started as `<runner> <file> <PORT>` and must serve HTTP on 127.0.0.1:PORT. All bodies are JSON unless stated; all state is in memory; responses are JSON with Content-Type application/json. Unknown routes return 404 {"error":"not found"}.

Task: todo list REST API.
- POST /todos body {"title": <non-empty string>} -> 201 {"id","title","done":false}. ids are integers 1,2,3,... and are never reused. Missing, non-string or empty/whitespace-only title -> 400 {"error":"title required"}.
- GET /todos -> 200 list of todos in id order. Optional query ?done=true or ?done=false filters by the done flag.
- GET /todos/<id> -> 200 todo or 404 {"error":"not found"}.
- PATCH /todos/<id> with body containing optional "title" (non-empty string, else 400 {"error":"title required"}) and optional "done" (boolean, else 400 {"error":"done must be boolean"}) -> 200 updated todo; 404 if missing.
- DELETE /todos/<id> -> 204 empty, or 404.
