import json

n = 30000
s = "[" + ",".join('{"id":%d,"name":"item%d","price":%d.5,"tags":["a","b"]}' % (i, i, i % 100) for i in range(n)) + "]"
data = json.loads(s)
total = sum(float(d["price"]) for d in data)
cnt = len([d for d in data if d["id"] % 3 == 0])
print(len(data), total, cnt, data[123]["name"])
