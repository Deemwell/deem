import sys

PRICE = {'small': 8, 'medium': 10, 'large': 12}
TOP = ('cheese', 'ham', 'olives', 'mushrooms')
state, size, tops, orders, rev = 'idle', None, [], 0, 0
for line in sys.stdin:
    s = line.strip().lower()
    if state != 'idle' and s == 'cancel':
        print('Order cancelled.')
        state = 'idle'
    elif state == 'idle':
        if s == 'order':
            print('Size? (small/medium/large)')
            state = 'size'
        elif s == 'status':
            print(f'Orders: {orders}, revenue: ${rev}')
        elif s == 'quit':
            print('Bye')
            break
        else:
            print("I can only take orders. Type 'order'.")
    elif state == 'size':
        if s in PRICE:
            size = s
            print('Toppings? (comma separated or none)')
            state = 'toppings'
        else:
            print('Please choose small, medium or large.')
    elif state == 'toppings':
        tops = [] if s == 'none' else [t.strip() for t in s.split(',')]
        bad = [t for t in tops if t not in TOP]
        if bad:
            print('Unknown topping: ' + bad[0])
        else:
            print('Confirm? (yes/no)')
            state = 'confirm'
    elif s == 'yes':
        total = PRICE[size] + len(tops)
        print(f"Order placed: {size} pizza with {', '.join(tops) or 'no toppings'}. Total: ${total}")
        orders += 1
        rev += total
        state = 'idle'
    elif s == 'no':
        print('Order cancelled.')
        state = 'idle'
    else:
        print('Please answer yes or no.')
