Write ONE self-contained program in a single file using only the language's standard library. It is started as `<runner> <file>`, reads a log from standard input and prints a report. Task: log analyzer.
A log line has the form `<timestamp> <LEVEL> <ip> <message...>` separated by single spaces; the message is the rest of the line (may contain spaces). LEVEL must be ERROR, WARN or INFO; a line with fewer than 4 fields or another level is malformed. Blank lines are ignored (not malformed).
Output:
```
ERROR: <n>
WARN: <n>
INFO: <n>
Top IPs:
<ip> <count>      (up to 3 lines: most frequent first, ties by ip as plain string ascending; counted over valid lines)
First error: <timestamp> <message>      (first ERROR line in input order, or "First error: none")
Malformed: <k>    (this line only if k > 0)
```
