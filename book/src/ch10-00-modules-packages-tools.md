# Modules, Packages and Tools

Split up a program when you can give one part a clear job of its own. A small module might
parse input while the entry point decides what to print. Put the code into a package when you
want those files, tests and dependencies to travel together.

A single source file is enough for a small program. When you want a reusable library,
dependencies or a repeatable test command, put the code in a package.

1. Split code with [Modules](ch10-01-modules.md).
2. Use the [command line](ch10-02-command-line.md) to build and run it.
3. Create a [package](ch10-03-packages.md) and commit its [lock file](ch10-04-dependencies.md) for a program.
4. Add [tests](ch10-06-testing.md) before [publishing](ch10-05-registries-and-publishing.md).
5. Choose the [build options](ch10-07-build-options.md) that match the behavior you need.

If you want to see these ideas in a working project first, start with [Your First Project](ch01-03-first-project.md).
