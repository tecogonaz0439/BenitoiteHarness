Run Benitoite tests in .bnt files or directories in the sandbox after benitoiteh inspects their effects and asks the user to confirm them.
Check them with benitoite_check with `tests` set to true first. You do not choose the allowed effects: benitoiteh passes the union of the selected tests' effects, including Assert.Check.
A directory runs every .bnt file under it except package.bnt and nested packages. A file passed directly makes it a single-file entry: the adjacent `package.bnt` settings and dependencies do not apply. To use settings or dependencies, pass the project directory instead.
The tool registers `{work}` as the harness project and `{tmp}` as a fresh directory for this run. It does not register `{secrets}`.
Documentation examples (`--doc`) are not included.
