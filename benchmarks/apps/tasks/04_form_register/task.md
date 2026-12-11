Write ONE self-contained program in a single file using only the language's standard library. It is started as `<runner> <file> <PORT>` and must serve HTTP on 127.0.0.1:PORT. all state is in memory; responses are JSON with Content-Type application/json except GET /form. Unknown routes return 404 {"error":"not found"}.

Task: user registration web form with server-side validation.
- GET /form -> 200 HTML (Content-Type text/html) containing a <form method="post" action="/register"> with three inputs named name, email, age (name="name", name="email", name="age") and a submit button.
- POST /register with an application/x-www-form-urlencoded body (fields name, email, age). Validation per field, error codes: "required" (missing or empty after trimming), "invalid", "out of range".
  * name: required.
  * email: required; invalid unless it matches local@domain.tld (exactly one '@', non-empty local part, a '.' in the domain with non-empty text on both sides).
  * age: required; invalid unless it is a whole number (digits only); out of range unless 18 <= age <= 120.
  If any field fails -> 422 {"errors": {<field>: <code>, ...}} listing all failing fields.
  If the email (compared case-insensitively) is already registered -> 409 {"errors":{"email":"taken"}} (checked only when all fields are valid).
  Otherwise -> 201 {"id","name","email","age"} with id 1,2,3,..., age as a JSON integer, name and email trimmed.
- GET /users -> 200 list of users in id order. GET /users/<id> -> 200 user or 404 {"error":"not found"}.
