# Understanding Ownership

When you see an owned value, ask who is responsible for cleaning it up. A list can change
owners as it passes through a program, and each handoff changes which scope will eventually
release it. Follow a single list through the examples before tracking several at once.

Ownership is the idea that lets Seto programs manage memory without a garbage collector and without you ever
writing `free`. Every program needs memory for the strings, lists and objects it creates, and every program has
to give that memory back when it is finished with it. Doing this by hand is a notorious source of bugs: memory
that is never released, memory released twice, memory used after it was released. A garbage collector avoids
those bugs by running in the background and tracing what is still reachable, at the price of pauses and extra
memory. Seto avoids them with a small set of rules that the *compiler* checks, so that the right amount of
memory is released at exactly the right moment, and the finished program carries no collector at all.

This chapter explains the rules and why they work. Take your time with it: almost every error message in the
rest of the book about "moved" or "borrowed" values is explained here.

* This page introduces the idea: what ownership is, and which values it applies to.
* [References and Borrowing](ch03-01-references-and-borrowing.md) shows how a function can *use* a value
  without taking it.
* [Moves and Clones](ch03-02-moves-and-clones.md) shows how ownership is handed over, and how to copy.
* [Scopes, Drops and Destructors](ch03-03-scopes-and-drops.md) explains exactly when memory is released, and
  how to run your own code at that moment.
* [Ownership in Branches and Loops](ch03-04-ownership-in-control-flow.md) shows how the rules follow the
  flow of your program.

## Two kinds of memory

A running program uses two areas of memory.

The **stack** holds the local variables of the functions that are currently running. It grows when a function is
called and shrinks when the function returns, automatically and very fast. Everything on the stack has a size
known in advance: an `i64` is always 8 bytes, a `bool` always one.

The **heap** holds everything whose size is not known in advance, or that has to outlive the function that made
it: the characters of a string, the items of a list, the fields of an object. A heap value is created by asking
the runtime's allocator for a block of memory, and the block stays reserved until someone gives it back.

```text
   stack (one frame per running function)             heap (blocks from the allocator)

   +--------------------------+
   | main                     |
   |   count = 3        (i64) |
   |   ratio = 0.5      (f64) |
   |   name  ------------------------------------>  +-----------------+
   |   scores ----------------------------+          | "ada"           |
   +--------------------------+           |          +-----------------+
                                          |
                                          +-------->  +-----------------+
                                                      | [90, 85, 100]   |
                                                      +-----------------+
```

Numbers and booleans live entirely in the variable. A string, list, dictionary or object is a small handle in the
variable that points to a block on the heap. The handle is cheap to copy; the block is not. Ownership is the
bookkeeping that says who is responsible for each block.

## The ownership rules

There are three rules, and the compiler enforces them for you:

1. **Every heap value has exactly one owner.** The owner is a variable (or a list item, a field, a closure...)
   that holds the handle.
2. **When the owner goes out of scope, the value is dropped.** Dropping frees the block, and runs the value's
   `__del__` method first if it has one.
3. **Ownership can move.** Assigning a value to another variable, passing it to a function or returning it hands
   the ownership over; the old owner can no longer be used.

Rule 1 is what makes rule 2 safe: if two owners could both free a block, one of them would free memory
that the other still uses. With exactly one owner, there is exactly one place where the block is freed, and
the compiler can see where that is.

## Which values are owned

Ownership applies to the types that live on the heap, and to the types built from them:

| Owned (moved, dropped) | Copied |
|---|---|
| `str`, `list[T]`, `dict[K, V]` | integers: `i8` ... `i64`, `u8` ... `u64` |
| class instances, enum values | floats: `f64` |
| tuples, `Option`, `Result` | `bool` |
| closures, channels, tasks | |

Numbers and booleans are *copied* whenever they are used: after `y = x`, both variables hold the number, and
changing one does not change the other. Everything in the left column has an owner, and `y = x` hands that
owner over.

```seto
x = 5
y = x
y += 1
print(x)
print(y)
```

Output:

```text
5
6
```

The two numbers are independent. The same code with a string behaves differently, because a string is owned:

```text
s = "hello"
t = s
print(s)
```

The compiler stops with:

```text
example.seto: error: line 3: use of moved value 's' (moved at line 2)
     3 | print(s)
       | ^^^^^^^^
```

After `t = s`, the string belongs to `t`. The name `s` is *moved*: the compiler remembers that it no longer
owns anything, and refuses the later use. The error names the variable and the line where the ownership went
away. The next pages explain how to keep using a value after handing it over (by borrowing it or by cloning it);
here the point is that the mistake is caught when the program is compiled, not when it crashes.

## A first look at dropping

Scope is the region of the program where a variable exists. A variable created in a function ends when the
function returns, and one created in a block ends with the block. When an owner's scope ends, its value is
dropped. A class can define `__del__` to observe this, which makes the rules visible:

```seto
class Resource:
    def __init__(self, name: str):
        self.name = name

    def __del__(self):
        print("released " + self.name)

def work():
    a = Resource("a")
    b = Resource("b")
    print("working")

print("start")
work()
print("finished")
```

Output:

```text
start
working
released b
released a
finished
```

`work` creates two resources. At the end of the function, in reverse order of creation, both are released:
`b` first, then `a`. Nobody wrote a `free`, and nobody has to remember to. The details, including what happens
with temporaries, loops and early `return`, are in
[Scopes, Drops and Destructors](ch03-03-scopes-and-drops.md).

## Giving ownership away

Passing a value to a function by value moves it into the function. The function's parameter is now the owner,
and when the function ends the parameter's scope ends, so the value is dropped there:

```seto
class Resource:
    def __init__(self, name: str):
        self.name = name

    def __del__(self):
        print("released " + self.name)

def consume(r: Resource):
    print("consuming " + r.name)

x = Resource("x")
consume(x)
print("after consume")
```

Output:

```text
consuming x
released x
after consume
```

The resource is released *inside* `consume`, before `after consume` is printed. The caller's `x` was moved, so
the program cannot use it afterwards: there is nothing left to use.

A function can also hand ownership *back* by returning the value. The caller becomes the owner:

```seto
class Resource:
    def __init__(self, name: str):
        self.name = name

    def __del__(self):
        print("released " + self.name)

def make(name: str) -> Resource:
    r = Resource(name)
    return r

def main():
    print("before")
    m = make("made")
    print("after")

main()
print("end")
```

Output:

```text
before
after
released made
end
```

The resource was created inside `make`, but it is not released there: `return r` moved it out to the caller, so
it lives for as long as `m` does, and is released at the end of `main`.

## Why not just copy everything?

If assigning a string copied its characters, there would be no need for ownership: every variable would have its
own block and could free it. That is simple, and for small values it is fine. It is also slow for big ones.
A list of a million items would be copied every time it was passed to a function, even a function that only
wanted to look at it.

Ownership gives the other choice. Moving a value is as cheap as copying a number (only the handle changes
hands), and the program says out loud when a real copy is wanted, by calling `.clone()`. You pay for copies only
where you write them.

## Why not a garbage collector?

A collector solves the same problem at run time. It needs to find out, while the program runs, which blocks are
still reachable, and that costs memory and time you cannot easily predict. Seto programs are compiled straight
to machine code with a tiny runtime: there is no collector thread, no pause, and a block is freed at a point you
can read off the source. The price is that you learn the rules in this chapter, and the compiler holds you to
them.

## Checking that nothing leaks

Because the compiler decides where every block is freed, Seto can check its own work. Running a program with
`SETO_DEBUG_LEAKS=1` makes the allocator poison freed memory and count the objects that are still alive when
the program ends. A correct program prints nothing extra. [Scopes, Drops and Destructors](ch03-03-scopes-and-drops.md)
shows what the report looks like. The test suite of Seto itself runs every example in this mode.

## Check your understanding

In an example that passes an owned list to a function, mark the owner immediately before the
call and inside the function. Then identify which scope is responsible for dropping the list.

## Summary

* Heap values (strings, lists, dictionaries, objects, tuples, `Option`, closures...) have exactly one owner.
  Numbers and booleans are copied.
* When an owner goes out of scope, its value is dropped: `__del__` runs, then the memory is freed.
* Assigning, passing by value and returning *move* ownership. A moved-from name cannot be used again, and the
  compiler enforces it.
* This gives deterministic, garbage-collector-free memory management: moves are cheap, copies are explicit,
  and the place where memory is freed is visible in the source.
