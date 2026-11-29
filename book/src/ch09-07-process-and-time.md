# The Process, Time and Random Numbers

When you run a command from a new shell or a scheduled job, its arguments and environment can
differ from your usual terminal. Handle absent configuration explicitly so the program can
explain what it needs.

## Read arguments

Use `args()` to get the program arguments as strings. Check how many were supplied before
indexing the list.

```seto
names = args()
if len(names) > 0:
    print("Hello,", names[0])
else:
    print("Supply a name to personalize the greeting.")
```

Save it as `greet.seto` and run `seto greet.seto Ada` to see `Hello, Ada`.

## Read configuration and wait

`env_var(name)` returns `Some(value)` when the variable exists and `None` when it is unset.
An empty value still counts as present. Decide how to handle both cases when reading configuration.

For a timed pause use the sleep operation. If a thread must wait for work to finish, use a
[task join](ch08-01-spawn-and-tasks.md) or [channel](ch08-02-channels.md) to wait for that event.
