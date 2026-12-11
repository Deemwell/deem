Write ONE self-contained program in a single file using only the language's standard library. It is started as `<runner> <file> <csv-file>` in a working directory that contains the CSV file. Task: sales report.
The CSV has a header `date,region,product,qty,price` and rows like `2024-01-01,north,apple,10,1.50`. A row is valid if it has 5 fields, qty is an integer and price is a decimal number; invalid rows (including blank lines) are skipped. Revenue of a row = qty * price.
Print to stdout AND write the same text to `report.txt` in the working directory:
```
Total revenue: <sum, 2 decimals>
Rows: <number of valid rows>
Skipped: <number of skipped rows>          (this line only if > 0)
By region:
<region> <revenue, 2 decimals>              (one line per region, revenue descending, ties by region name ascending)
Top product: <name> (<total qty> units)    (largest total qty, ties by name ascending; "Top product: none" if no valid rows)
```
