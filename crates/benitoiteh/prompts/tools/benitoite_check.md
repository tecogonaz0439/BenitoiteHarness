Check a Benitoite script, or the main.bnt of a directory, without running it.
Set `tests` to true to check a file, or every .bnt file under a directory, without requiring `main` and without running tests (like `benitoite test --check`).
Documentation examples (`--doc`) are not checked.
A file passed directly makes it a single-file entry: the adjacent `package.bnt` settings and dependencies do not apply. To use settings or dependencies, pass the project directory instead. A file also resolves imports from its own directory; to check a module that imports others by names from the project root, pass the project directory with `tests` set to true.
