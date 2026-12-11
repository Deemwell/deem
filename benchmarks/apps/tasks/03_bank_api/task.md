Write ONE self-contained program in a single file using only the language's standard library. It is started as `<runner> <file> <PORT>` and must serve HTTP on 127.0.0.1:PORT. All bodies are JSON unless stated; all state is in memory; responses are JSON with Content-Type application/json. Unknown routes return 404 {"error":"not found"}.

Task: bank accounts REST API (integer amounts, no cents).
- POST /accounts body {"owner": <non-empty string>} -> 201 {"id","owner","balance":0}; ids 1,2,3,...; bad owner -> 400 {"error":"owner required"}.
- GET /accounts/<id> -> 200 account or 404 {"error":"not found"}.
- POST /accounts/<id>/deposit and /accounts/<id>/withdraw with body {"amount": <positive integer>} -> 200 updated account. amount not a positive integer (booleans do not count as integers) -> 400 {"error":"invalid amount"}. Unknown account -> 404. Withdraw more than the balance -> 409 {"error":"insufficient funds"} and balance unchanged.
- POST /transfer body {"from": id, "to": id, "amount": positive integer} -> 200 {"from": <account>, "to": <account>} after the move. Checks in order: invalid amount 400 {"error":"invalid amount"}; from == to 400 {"error":"same account"}; either account unknown 404; insufficient funds 409 {"error":"insufficient funds"} (nothing changes).
- GET /accounts/<id>/history -> 200 list of {"type": "deposit"|"withdraw"|"transfer_in"|"transfer_out", "amount": n} in chronological order.
