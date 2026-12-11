Write ONE self-contained program in a single file using only the language's standard library. It is started as `<runner> <file>`, reads from standard input and prints the result. Task: robot on a grid.
Input: the map lines (rows of equal length: `#` wall, `.` free, `R` robot start (a free cell), `G` goal (a free cell)), then an empty line, then one line of commands made of F (move one cell forward), L (turn 90 degrees left in place), R (turn 90 degrees right in place). The robot starts facing north (up). Moving forward into a wall or off the map does not move the robot and counts as a bump. Whitespace/unknown letters in the command line are ignored.
Output four lines:
```
pos: <row>,<col>        (0-based, row 0 is the top line)
facing: <N|E|S|W>
bumps: <number of bumps>
goal: <reached|not reached>      (reached if the robot stood on a G cell at any moment, including the start)
```
